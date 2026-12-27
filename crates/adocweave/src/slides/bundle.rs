//! Build offline slides. A failed build exposes diagnostics and dependencies,
//! never an incomplete output directory or HTML page.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use adocweave_core::output::diagnostics::{Diagnostic, Severity, sort_diagnostics};
use adocweave_core::output::html::{HtmlRegionError, HtmlSlidePlan};
use adocweave_core::preprocess::PreprocessedAnalysis;
use adocweave_core::resolution::RenderInputs;
use adocweave_core::{CancellationCheck, OutputLimits};
use adocweave_project::{
    BundleFile, BundleMediaType, BundleSnapshot, ProjectAuthority, ProjectBinaryResource,
    ProjectLimits, ProjectObservationCandidate, ProjectResourceLimits, ProjectTargetResult,
    ProjectUsage,
    slides::{problem, resolve_aspect_ratio},
};

use super::{Audience, Deck, data, helper, images, page, selection, styles};
use crate::cli_error::CliError;

const SPEAKER_SCRIPT_HASH: &str = "sha256-GzCveToXhSIzS3M5eQeRm3McVRB7cYneYKwTkzA3wDk=";

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SlideMetadata {
    schema_version: u32,
    audience: Audience,
}

pub(crate) fn audience_from_bundle(bundle: &BundleSnapshot) -> Result<Audience, CliError> {
    if bundle.file("index.html").is_none_or(|file| {
        file.media_type != BundleMediaType::Html || std::str::from_utf8(&file.bytes).is_err()
    }) {
        return Err(CliError::Slides(
            "managed slide bundle must contain a UTF-8 index.html page".to_owned(),
        ));
    }
    let file = bundle
        .file("slides.json")
        .filter(|file| file.media_type == BundleMediaType::Json)
        .ok_or_else(|| {
            CliError::Slides("slide metadata is missing; regenerate the slide bundle".to_owned())
        })?;
    let metadata: SlideMetadata = serde_json::from_slice(&file.bytes)
        .map_err(|error| CliError::Slides(format!("invalid slide metadata: {error}")))?;
    if metadata.schema_version != 1 {
        return Err(CliError::Slides(
            "unsupported slide metadata version; regenerate the slide bundle".to_owned(),
        ));
    }
    Ok(metadata.audience)
}

pub(crate) struct Build {
    pub(crate) result: Stage<GeneratedBundle>,
    pub(crate) diagnostics: Vec<Diagnostic>,
    pub(crate) observations: Vec<ProjectObservationCandidate>,
}

pub(super) type Stage<T> = Result<T, Failure>;

pub(crate) enum Failure {
    Diagnostics,
    Error(CliError),
}

impl From<CliError> for Failure {
    fn from(error: CliError) -> Self {
        Self::Error(error)
    }
}

pub(crate) struct GeneratedBundle {
    pub(crate) html: String,
    files: Vec<BundleFile>,
}

impl GeneratedBundle {
    pub(crate) fn into_files(mut self) -> Vec<BundleFile> {
        self.files.push(BundleFile {
            path: "index.html".into(),
            media_type: BundleMediaType::Html,
            bytes: self.html.into_bytes(),
        });
        self.files
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Output {
    Directory(Audience),
    Preview(Audience),
    SingleFile,
}

impl Output {
    pub(super) fn audience(self) -> Audience {
        match self {
            Self::Directory(audience) | Self::Preview(audience) => audience,
            Self::SingleFile => Audience::Public,
        }
    }
}

pub(crate) struct Options<'a> {
    pub(crate) output: Output,
    pub(crate) helper: Option<&'a Path>,
    pub(crate) data: &'a crate::arguments::SlidesData,
}

fn helper_notices(notices: &super::helper::protocol::Notices, files: &mut Vec<BundleFile>) {
    if let Some(math) = &notices.math {
        for (path, text) in [
            ("licenses/math-font-attribution.txt", &math.font_attribution),
            ("licenses/math-font-license.txt", &math.font_license),
            ("licenses/math-font-lppl.txt", &math.lppl_license),
            ("licenses/mathjax-license.txt", &math.mathjax_license),
        ] {
            files.push(static_file(path, BundleMediaType::Text, text.as_bytes()));
        }
    }
    if let Some(citations) = &notices.citations {
        for (path, text) in [
            ("licenses/citations-attribution.txt", &citations.attribution),
            ("licenses/citations-license.txt", &citations.license),
        ] {
            files.push(static_file(path, BundleMediaType::Text, text.as_bytes()));
        }
    }
}

/// HTTP servers add frame-ancestors, which browsers ignore in a meta policy.
pub(crate) fn content_security_policy(audience: Audience) -> String {
    let speaker = if audience == Audience::Presenter {
        format!(" '{SPEAKER_SCRIPT_HASH}'")
    } else {
        String::new()
    };
    format!(
        "default-src 'none'; base-uri 'none'; object-src 'none'; script-src 'self'{speaker}; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; media-src 'self'; connect-src 'self'; frame-src 'self'; form-action 'none'"
    )
}

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn static_file(path: &str, media_type: BundleMediaType, bytes: &[u8]) -> BundleFile {
    BundleFile {
        path: path.to_owned(),
        media_type,
        bytes: bytes.to_vec(),
    }
}

pub(super) fn fixed_files(output: Output) -> Vec<BundleFile> {
    let audience = output.audience();
    let mut files = Vec::new();
    if output != Output::SingleFile {
        files.push(static_file(
            "slides.json",
            BundleMediaType::Json,
            &serde_json::to_vec(&SlideMetadata {
                schema_version: 1,
                audience,
            })
            .expect("slide metadata contains only serializable fields"),
        ));
    }
    files.extend([
        static_file(
            "assets/reveal.js",
            BundleMediaType::JavaScript,
            include_bytes!("../../assets/revealjs/reveal.js"),
        ),
        static_file(
            "assets/reset.css",
            BundleMediaType::Css,
            include_bytes!("../../assets/revealjs/reset.css"),
        ),
        static_file(
            "assets/reveal.css",
            BundleMediaType::Css,
            include_bytes!("../../assets/revealjs/reveal.css"),
        ),
        static_file(
            "assets/theme.css",
            BundleMediaType::Css,
            include_bytes!("../../assets/slides/theme.css"),
        ),
        static_file(
            "assets/content.css",
            BundleMediaType::Css,
            include_bytes!("../../assets/slides/content.css"),
        ),
        static_file(
            "licenses/revealjs.txt",
            BundleMediaType::Text,
            include_bytes!("../../assets/revealjs/LICENSE.revealjs.txt"),
        ),
        static_file(
            "licenses/fitty.txt",
            BundleMediaType::Text,
            include_bytes!("../../assets/revealjs/LICENSE.fitty.txt"),
        ),
    ]);
    let mut notice = "reveal.js 6.0.2 and its bundled fitty 2.4.2 are distributed under their accompanying MIT licenses.\n".to_owned();
    if audience == Audience::Presenter {
        files.push(static_file(
            "assets/notes.js",
            BundleMediaType::JavaScript,
            include_bytes!("../../assets/revealjs/notes.js"),
        ));
        files.push(static_file(
            "licenses/marked.txt",
            BundleMediaType::Text,
            include_bytes!("../../assets/revealjs/LICENSE.marked.txt"),
        ));
        notice.push_str(
            "The speaker notes plugin bundles marked 17.0.5 under its accompanying MIT license.\n",
        );
    }
    if matches!(output, Output::Preview(_)) {
        // Register the preview listener before bootstrap can signal readiness.
        files.push(static_file(
            "assets/preview.css",
            BundleMediaType::Css,
            include_bytes!("../../assets/slides/preview.css"),
        ));
        files.push(static_file(
            "assets/preview.js",
            BundleMediaType::JavaScript,
            include_bytes!("../../assets/slides/preview.js"),
        ));
    }
    files.push(static_file(
        "assets/bootstrap.js",
        BundleMediaType::JavaScript,
        include_bytes!("../../assets/slides/bootstrap.js"),
    ));
    files.push(static_file(
        "licenses/NOTICE.txt",
        BundleMediaType::Text,
        notice.as_bytes(),
    ));
    files
}

/// One request budget and observation log for CSS, helper data and images.
/// Keep observations on all exit paths, including a partially read batch.
pub(super) struct Resources<'a> {
    pub(super) authority: &'a ProjectAuthority,
    cancellation: &'a dyn CancellationCheck,
    remaining: ProjectResourceLimits,
    observations: Vec<ProjectObservationCandidate>,
}

impl Resources<'_> {
    pub(super) fn read(
        &mut self,
        roots: &[PathBuf],
        paths: &[PathBuf],
    ) -> Result<Vec<ProjectBinaryResource>, CliError> {
        let files = self
            .authority
            .read_binary_resources(
                roots,
                paths,
                self.remaining,
                self.cancellation,
                &mut self.observations,
            )
            .map_err(CliError::Project)?;
        self.remaining.max_files -= files.len();
        for file in &files {
            self.remaining.max_total_bytes -= file.bytes.len() as u64;
        }
        Ok(files)
    }
}

pub(crate) fn remaining_resources(
    target: &ProjectTargetResult,
    limits: ProjectLimits,
    usage: &ProjectUsage,
) -> ProjectResourceLimits {
    let configured = target.config.config.resource_limits();
    ProjectResourceLimits {
        max_files: configured
            .max_files
            .min(limits.resources.max_files)
            .saturating_sub(usage.read_operations as usize),
        max_resource_bytes: configured
            .max_resource_bytes
            .min(limits.resources.max_resource_bytes),
        max_total_bytes: configured
            .max_total_bytes
            .min(limits.resources.max_total_bytes)
            .saturating_sub(usage.read_bytes),
    }
}

pub(super) fn check(diagnostics: &[Diagnostic]) -> Stage<()> {
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        Err(Failure::Diagnostics)
    } else {
        Ok(())
    }
}

fn host<T>(result: helper::HostResult<T>, diagnostics: &mut Vec<Diagnostic>) -> Stage<T> {
    result.map_err(|error| {
        if let Some(range) = error.range {
            problem(diagnostics, error.code, &error.message, range);
            Failure::Diagnostics
        } else {
            Failure::Error(CliError::Slides(error.to_string()))
        }
    })
}

pub(crate) fn build(
    preprocessed: &PreprocessedAnalysis,
    target: &ProjectTargetResult,
    authority: &ProjectAuthority,
    primary_base: &Path,
    options: Options<'_>,
    remaining_resources: ProjectResourceLimits,
    cancellation: &dyn CancellationCheck,
) -> Build {
    let mut job = Generation {
        preprocessed,
        target,
        primary_base,
        options,
        resources: Resources {
            authority,
            cancellation,
            remaining: remaining_resources,
            observations: Vec::new(),
        },
        diagnostics: preprocessed.analysis.diagnostics().to_vec(),
    };
    let result = job.generate();
    sort_diagnostics(&mut job.diagnostics);
    Build {
        result,
        diagnostics: job.diagnostics,
        observations: job.resources.observations,
    }
}

struct Generation<'a> {
    preprocessed: &'a PreprocessedAnalysis,
    target: &'a ProjectTargetResult,
    primary_base: &'a Path,
    options: Options<'a>,
    resources: Resources<'a>,
    diagnostics: Vec<Diagnostic>,
}

struct Prepared {
    styles: Vec<BundleFile>,
    helper: helper::Prepared,
    images: images::Images,
}

impl Generation<'_> {
    fn generate(&mut self) -> Stage<GeneratedBundle> {
        let analysis = &self.preprocessed.analysis;
        let mut deck = Deck::compile(analysis.document());
        self.diagnostics.append(&mut deck.diagnostics);
        let aspect_ratio = resolve_aspect_ratio(analysis, &mut self.diagnostics)
            .map_err(|message| CliError::Usage(message.to_owned()))?;
        if let Some(name) = self
            .target
            .config
            .config
            .analysis()
            .attributes
            .keys()
            .find(|name| name.starts_with("revealjs_") || name.as_str() == "notitle")
        {
            return Err(CliError::Usage(format!(
                "unsupported reveal.js configuration attribute: {name}"
            ))
            .into());
        }
        let plan = deck
            .plan()
            .map_err(|error| render_error(error, &mut self.diagnostics))?;
        let selection = selection::select(
            analysis,
            &plan,
            self.options.output.audience(),
            self.options.data,
            &mut self.diagnostics,
        );
        let selected = host(selection, &mut self.diagnostics)?;
        check(&self.diagnostics)?;

        let prepared = self.prepare(selected)?;
        let helper = self.run_helper(&deck, &prepared.helper)?;
        let (body, images) = self.render(&deck, &plan, helper.inputs, prepared.images)?;
        self.package(
            &deck,
            &body,
            aspect_ratio.as_deref(),
            prepared.styles,
            images,
            &helper.notices,
        )
    }

    fn prepare(&mut self, selected: selection::Selected<'_>) -> Stage<Prepared> {
        let config = &self.target.config.config;
        let default_roots = [
            self.resources.authority.project_root().to_owned(),
            self.primary_base.to_owned(),
        ];
        let roots = if config.resource_roots().is_empty() {
            &default_roots
        } else {
            config.resource_roots()
        };
        let styles = styles::load(config, &mut self.resources, roots)?;
        let math = selected
            .content
            .iter()
            .into_iter()
            .any(|(_, scope)| !scope.equations.is_empty());
        let data_inputs = data::load(
            self.options.data,
            math,
            selected.use_csl,
            &mut self.resources,
            roots,
        )?;
        if let Some(csl) = &data_inputs.csl {
            let keys = csl
                .items
                .iter()
                .filter_map(|item| item.get("id").and_then(serde_json::Value::as_str))
                .collect::<BTreeSet<_>>();
            for citation in selected
                .content
                .body
                .citations
                .iter()
                .chain(&selected.content.notes.citations)
            {
                if citation
                    .keys
                    .iter()
                    .any(|key| !keys.contains(key.value.as_str()))
                {
                    problem(
                        &mut self.diagnostics,
                        "slides-citation-unknown",
                        "citation key is absent from the supplied bibliography",
                        citation.range,
                    );
                }
            }
        }

        check(&self.diagnostics)?;

        let prepared = helper::prepare(
            &self.preprocessed.analysis,
            selected.content,
            config.math_extensions(),
            data_inputs.macros,
            data_inputs.csl,
        );
        let helper = host(prepared, &mut self.diagnostics)?;
        helper_diagnostics(&helper, &helper.diagnostics, &mut self.diagnostics);
        check(&self.diagnostics)?;
        let images = images::load(
            self.preprocessed,
            self.target,
            self.primary_base,
            selected.images,
            &mut self.resources,
            &mut self.diagnostics,
        )?;
        Ok(Prepared {
            styles,
            helper,
            images,
        })
    }

    fn run_helper(
        &mut self,
        deck: &Deck<'_>,
        prepared: &helper::Prepared,
    ) -> Stage<helper::ValidatedResults> {
        let result = helper::execute_sync(
            prepared,
            self.options.helper,
            self.resources.cancellation,
            helper::ProcessLimits::default(),
            &deck.reserved_ids(),
        );
        let helper = host(result, &mut self.diagnostics)?;
        helper_diagnostics(prepared, &helper.diagnostics, &mut self.diagnostics);
        check(&self.diagnostics)?;
        Ok(helper)
    }

    fn render(
        &mut self,
        deck: &Deck<'_>,
        plan: &HtmlSlidePlan<'_>,
        inputs: helper::protocol::Scopes<RenderInputs>,
        images: images::Images,
    ) -> Stage<(String, Vec<BundleFile>)> {
        let mut policy = self.target.config.config.html_policy().clone();
        // Only ordinary HTML honors the two optional inline presentations.
        policy.render_ui_macros = false;
        policy.preserve_cjk_macro_space = false;
        // The only resource resolutions here are verified, digest-named files.
        policy.active_urls.allow_resolved_relative = true;
        let limits = OutputLimits::default();
        let output = self.options.output;
        let mut body = inputs.body.with_resources(images.resolved.body);
        let notes = inputs.notes.with_resources(images.resolved.notes);
        let files = if output == Output::SingleFile {
            let embedded =
                page::embedded_images(&images.files, body.resources(), limits.max_output_bytes)?;
            body = body.with_embedded_images(embedded);
            Vec::new()
        } else {
            images.files.into_values().collect()
        };
        let mut rendered = deck
            .render(plan, output.audience(), &policy, &body, &notes, limits)
            .map_err(|error| render_error(error, &mut self.diagnostics))?;
        let known = self
            .diagnostics
            .iter()
            .map(|item| item.id.as_str())
            .collect::<BTreeSet<_>>();
        rendered
            .diagnostics
            .retain(|item| !known.contains(item.id.as_str()));
        self.diagnostics.extend(rendered.diagnostics);
        check(&self.diagnostics)?;
        Ok((rendered.html, files))
    }

    fn package(
        &self,
        deck: &Deck<'_>,
        body: &str,
        aspect_ratio: Option<&str>,
        styles: Vec<BundleFile>,
        images: Vec<BundleFile>,
        notices: &helper::protocol::Notices,
    ) -> Stage<GeneratedBundle> {
        let analysis = &self.preprocessed.analysis;
        let language = analysis
            .attribute_environment()
            .resolve_at("lang", analysis.document().header().end)
            .and_then(|value| value.value.ok().flatten())
            .unwrap_or("");
        let output = self.options.output;
        let options = page::Options {
            output,
            language,
            aspect_ratio,
            attribution: notices
                .citations
                .as_ref()
                .map(|notices| notices.attribution.as_str()),
        };
        let mut files = fixed_files(output);
        files.extend(styles);
        helper_notices(notices, &mut files);
        let html = page::render(
            deck,
            body,
            options,
            &files,
            OutputLimits::default().max_output_bytes,
        )?;
        if output == Output::SingleFile {
            files.clear();
        } else {
            files.extend(images);
        }
        Ok(GeneratedBundle { html, files })
    }
}

fn helper_diagnostics(
    prepared: &helper::Prepared,
    reports: &[helper::HostDiagnostic],
    diagnostics: &mut Vec<Diagnostic>,
) {
    for diagnostic in reports {
        let range = diagnostic
            .range
            .or_else(|| {
                diagnostic
                    .scope
                    .zip(diagnostic.key.as_ref())
                    .and_then(|(scope, key)| prepared.sources.get(&(scope, key.clone())).copied())
            })
            .unwrap_or_else(|| {
                adocweave_core::text::TextRange::new(
                    adocweave_core::text::TextSize::ZERO,
                    adocweave_core::text::TextSize::ZERO,
                )
                .expect("empty range")
            });
        problem(diagnostics, &diagnostic.code, &diagnostic.message, range);
        if diagnostic.severity == super::helper::protocol::Severity::Warning {
            diagnostics.last_mut().expect("added diagnostic").severity = Severity::Warning;
        }
    }
}

fn render_error(error: HtmlRegionError, diagnostics: &mut Vec<Diagnostic>) -> Failure {
    let (code, range) = match &error {
        HtmlRegionError::OutputLimit { limit, actual } => {
            return Failure::Error(CliError::OutputLimit {
                limit: *limit,
                actual: *actual as u64,
            });
        }
        HtmlRegionError::GeneratedIdCollision { range, .. } => {
            ("slides-generated-id-collision", *range)
        }
        HtmlRegionError::FootnoteOutsideScope { range } => {
            ("slides-footnote-outside-scope", *range)
        }
        HtmlRegionError::ReferenceOutsideScope { range } => {
            ("slides-reference-outside-scope", *range)
        }
        _ => return Failure::Error(CliError::Slides(error.to_string())),
    };
    problem(diagnostics, code, &error.to_string(), range);
    Failure::Diagnostics
}
