use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use adocweave_core::{CancellationCheck, CancellationToken};
use adocweave_project::{
    ProjectAnalysis, ProjectAuthority, ProjectError, ProjectLimits, ProjectObservationAccess,
    ProjectObservationKind, ProjectRequest, ProjectResourceResult, ProjectTarget,
    ProjectTargetResult, process,
};

use super::html_policy::{self, StylesheetArgument};
use crate::arguments::SlidesData;
use crate::preview;
use crate::slides::{Audience, bundle};

#[derive(Debug)]
pub(crate) enum Error {
    Input(String),
    Server(preview::Error),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ServerOptions {
    pub(crate) bind: IpAddr,
    pub(crate) port: u16,
    pub(crate) debounce_ms: u64,
}

pub(crate) struct RunRequest<'request> {
    pub(crate) project: ProjectRequest,
    pub(crate) watch: PreviewWatchAccess,
    pub(crate) css: &'request [StylesheetArgument],
    pub(crate) slides: Option<SlideOptions<'request>>,
    pub(crate) server: ServerOptions,
}

#[derive(Clone, Copy)]
pub(crate) struct SlideOptions<'a> {
    pub(crate) audience: Audience,
    pub(crate) helper: Option<&'a Path>,
    pub(crate) data: &'a SlidesData,
}

/// Retained filesystem access used only to detect changes between builds.
///
/// Source used for rendering is read exclusively by `adocweave-project`.
/// Polling retains opened roots so replacing a path in the ambient namespace
/// cannot redirect the preview to a different directory.
pub(crate) struct PreviewWatchAccess {
    access: ProjectObservationAccess,
}

impl PreviewWatchAccess {
    pub(crate) fn from_authority(authority: &ProjectAuthority) -> Self {
        Self {
            access: authority.observation_access(),
        }
    }

    fn snapshot(
        &self,
        dependencies: &[preview::Dependency],
    ) -> BTreeMap<preview::Dependency, preview::Fingerprint> {
        let mut observer = self.access.observer();
        dependencies
            .iter()
            .cloned()
            .map(|dependency| {
                let kind = match dependency.kind() {
                    preview::DependencyKind::Contents => ProjectObservationKind::Contents,
                    preview::DependencyKind::ContentsNoSymlinks => {
                        ProjectObservationKind::ContentsNoSymlinks
                    }
                    preview::DependencyKind::Existence => ProjectObservationKind::Existence,
                    preview::DependencyKind::BinaryContentsNoSymlinks => {
                        ProjectObservationKind::BinaryContentsNoSymlinks
                    }
                };
                let fingerprint = preview::Fingerprint::from_observation(
                    observer.observe(dependency.path(), kind),
                );
                (dependency, fingerprint)
            })
            .collect()
    }
}

fn preview_request(mut request: ProjectRequest) -> Result<ProjectRequest, Error> {
    let [ProjectTarget::Path(path) | ProjectTarget::PathNoSymlinks(path)] =
        request.targets.as_slice()
    else {
        return Err(Error::Input(
            "preview requires exactly one AsciiDoc file".to_owned(),
        ));
    };
    request.targets = vec![ProjectTarget::PathNoSymlinks(path.clone())];
    Ok(request)
}

pub(crate) fn run(request: RunRequest<'_>, shutdown: &AtomicBool) -> Result<(), Error> {
    if !request.server.bind.is_loopback() {
        eprintln!(
            "warning: preview is exposed on non-loopback address {}; rendered content may be visible to other hosts",
            request.server.bind
        );
    }
    let template = preview_request(request.project)?;
    let snapshot_watch = request.watch;
    preview::run(
        preview::Options {
            bind: request.server.bind,
            port: request.server.port,
            debounce: Duration::from_millis(request.server.debounce_ms),
        },
        |cancellation| {
            build_with_slides(template.clone(), request.css, request.slides, cancellation)
        },
        move |dependencies| snapshot_watch.snapshot(dependencies),
        shutdown,
    )
    .map_err(Error::Server)
}

#[cfg(test)]
fn build(
    request: ProjectRequest,
    css: &[StylesheetArgument],
    cancellation: &CancellationToken,
) -> Result<preview::Build, String> {
    build_with_slides(request, css, None, cancellation)
}

fn failure(
    message: String,
    dependencies: BTreeMap<preview::Dependency, preview::Fingerprint>,
    slides: Option<SlideOptions<'_>>,
) -> preview::Build {
    match slides {
        Some(options) => preview::Build::slide_failure(message, dependencies, options.audience),
        None => preview::Build::failure(message, dependencies),
    }
}

fn build_with_slides(
    request: ProjectRequest,
    css: &[StylesheetArgument],
    slides: Option<SlideOptions<'_>>,
    cancellation: &CancellationToken,
) -> Result<preview::Build, String> {
    let authority = request.authority.clone();
    let limits = request.limits;
    let result = match process(request, cancellation) {
        Ok(result) => result,
        Err(ProjectError::Cancelled) => return Err(ProjectError::Cancelled.to_string()),
        Err(error) => {
            let dependencies = error
                .repair_candidate()
                .map_or_else(BTreeMap::new, |candidate| {
                    let dependency = dependency(candidate);
                    BTreeMap::from([(
                        dependency,
                        preview::Fingerprint::from_observation(candidate.observation.clone()),
                    )])
                });
            return Ok(failure(error.to_string(), dependencies, slides));
        }
    };
    let mut dependencies = dependencies(&result.resources);
    let Some(target) = result.targets.first() else {
        return Ok(failure(
            "project processing returned no preview target".to_owned(),
            dependencies,
            slides,
        ));
    };
    merge_dependencies(&mut dependencies, &target.resources);
    if let Err(error) = &target.analysis {
        // Include roots can fail to open before any individual file was observed.
        let mut observer = authority.observation_access().observer();
        for root in target.config.config.resource_roots() {
            let observed = observer.observe(root, ProjectObservationKind::Existence);
            if observed == adocweave_project::ProjectResourceObservation::missing() {
                dependencies.insert(
                    preview::Dependency::existence(root.clone()),
                    preview::Fingerprint::from_observation(observed),
                );
            }
        }
        return Ok(failure(error.to_string(), dependencies, slides));
    }
    if let Some(options) = slides {
        return build_slides(
            target,
            options,
            &authority,
            limits,
            &result.usage,
            dependencies,
            cancellation,
        );
    }
    Ok(build_target(
        target,
        css,
        dependencies,
        authority.project_root(),
    ))
}

fn build_slides(
    target: &ProjectTargetResult,
    options: SlideOptions<'_>,
    authority: &ProjectAuthority,
    limits: ProjectLimits,
    usage: &adocweave_project::ProjectUsage,
    mut dependencies: BTreeMap<preview::Dependency, preview::Fingerprint>,
    cancellation: &CancellationToken,
) -> Result<preview::Build, String> {
    let slides = Some(options);
    let Ok(ProjectAnalysis::Render(analysis)) = &target.analysis else {
        return Err("slide preview requires a rendered project target".to_owned());
    };
    let remaining = bundle::remaining_resources(target, limits, usage);
    let primary_base = target
        .path
        .as_deref()
        .and_then(Path::parent)
        .unwrap_or_else(|| authority.project_root());
    let built = bundle::build(
        analysis,
        target,
        authority,
        primary_base,
        bundle::Options {
            output: bundle::Output::Preview(options.audience),
            helper: options.helper,
            data: options.data,
        },
        remaining,
        cancellation,
    );
    merge_observations(&mut dependencies, &built.observations);
    let bundle = match built.result {
        Ok(bundle) => Some(bundle),
        Err(bundle::Failure::Diagnostics) => None,
        Err(bundle::Failure::Error(error)) if cancellation.is_cancelled() => {
            return Err(error.to_string());
        }
        Err(bundle::Failure::Error(error)) => {
            return Ok(failure(error.to_string(), dependencies, slides));
        }
    };
    let diagnostics = preview_diagnostics(target, &built.diagnostics, authority.project_root())?;
    let Some(bundle) = bundle else {
        let mut failed = failure(
            "slide generation reported errors".to_owned(),
            dependencies,
            slides,
        );
        failed.diagnostics = preview::serialize_diagnostics(&diagnostics);
        return Ok(failed);
    };
    let snapshot = match adocweave_project::BundleSnapshot::from_files(
        bundle.into_files(),
        limits,
        cancellation,
    ) {
        Ok(snapshot) => snapshot,
        Err(error) if cancellation.is_cancelled() => return Err(error.to_string()),
        Err(error) => return Ok(failure(error.to_string(), dependencies, slides)),
    };
    let audience = match bundle::audience_from_bundle(&snapshot) {
        Ok(audience) => audience,
        Err(error) => return Ok(failure(error.to_string(), dependencies, slides)),
    };
    Ok(preview::Build::slides(
        snapshot,
        audience,
        preview::serialize_diagnostics(&diagnostics),
        dependencies,
    ))
}

fn merge_observations(
    dependencies: &mut BTreeMap<preview::Dependency, preview::Fingerprint>,
    observations: &[adocweave_project::ProjectObservationCandidate],
) {
    for candidate in observations {
        dependencies.insert(
            dependency(candidate),
            preview::Fingerprint::from_observation(candidate.observation.clone()),
        );
    }
}

fn checked(
    target: &ProjectTargetResult,
) -> Result<&adocweave_project::ProjectExpandedAnalysis, String> {
    match &target.analysis {
        Ok(ProjectAnalysis::Checked(analysis)) => Ok(analysis),
        Ok(_) => Err("preview requires projected diagnostics".to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

fn preview_diagnostics(
    target: &ProjectTargetResult,
    output: &[adocweave_core::output::diagnostics::Diagnostic],
    current: &Path,
) -> Result<Vec<preview::PreviewDiagnostic>, String> {
    let (input, projected) = match &target.analysis {
        Ok(ProjectAnalysis::Checked(analysis)) => (&analysis.preprocessed, Some(analysis.as_ref())),
        // Slide generation already combines analysis and rendering diagnostics.
        Ok(ProjectAnalysis::Render(input)) => (input.as_ref(), None),
        _ => return Err("preview requires an expanded document".to_owned()),
    };
    let sources = crate::project_command::diagnostic_sources(target, current)
        .map_err(|error| error.to_string())?;
    let mut locations = crate::check_output::SourceLocations::new(input, &sources);
    projected
        .into_iter()
        .flat_map(|document| document.diagnostics())
        .map(|(item, _)| (&item.diagnostic, Some(item.origins.as_slice())))
        .chain(output.iter().map(|diagnostic| (diagnostic, None)))
        .map(|(diagnostic, origins)| {
            let mut report = super::convert::DiagnosticReport::default();
            report
                .push(&mut locations, diagnostic, origins)
                .map_err(|error| error.to_string())?;
            let mut diagnostic = diagnostic.clone();
            diagnostic.message = report.output.trim_end().to_owned();
            Ok(preview::PreviewDiagnostic::Analysis(diagnostic))
        })
        .collect()
}

fn build_target(
    target: &ProjectTargetResult,
    css: &[StylesheetArgument],
    dependencies: BTreeMap<preview::Dependency, preview::Fingerprint>,
    current: &Path,
) -> preview::Build {
    let render = || -> Result<_, String> {
        let analysis = checked(target)?;
        let policy =
            html_policy::build_project(&target.config.config, &target.resources, true, css)
                .map_err(|error| error.to_string())?;
        let mut output =
            html_policy::render_checked(analysis.preprocessed.analysis.document(), &policy)
                .map_err(|error| error.to_string())?;
        output.diagnostics.retain(|item| {
            !adocweave_core::output::html::checked_during_analysis(
                &analysis.preprocessed.analysis,
                item,
            )
        });
        let diagnostics = preview_diagnostics(target, &output.diagnostics, current)?;
        Ok((
            output.html,
            diagnostics,
            html_policy::external_origins(&policy),
        ))
    };
    match render() {
        Ok((html, diagnostics, origins)) => preview::Build::new(
            html,
            preview::serialize_diagnostics(&diagnostics),
            dependencies,
        )
        .with_style_origins(origins),
        Err(message) => preview::Build::failure(message, dependencies),
    }
}

fn dependencies(
    resources: &[ProjectResourceResult],
) -> BTreeMap<preview::Dependency, preview::Fingerprint> {
    let mut dependencies = BTreeMap::new();
    merge_dependencies(&mut dependencies, resources);
    dependencies
}

fn merge_dependencies(
    dependencies: &mut BTreeMap<preview::Dependency, preview::Fingerprint>,
    resources: &[ProjectResourceResult],
) {
    for resource in resources {
        let Some(observation) = resource.observation.as_ref() else {
            continue;
        };
        let dependency = dependency(observation);
        let fingerprint = preview::Fingerprint::from_observation(observation.observation.clone());
        dependencies.insert(dependency, fingerprint);
    }
}

fn dependency(candidate: &adocweave_project::ProjectObservationCandidate) -> preview::Dependency {
    match candidate.kind {
        ProjectObservationKind::Contents => preview::Dependency::contents(candidate.path.clone()),
        ProjectObservationKind::ContentsNoSymlinks => {
            preview::Dependency::contents_no_symlinks(candidate.path.clone())
        }
        ProjectObservationKind::Existence => preview::Dependency::existence(candidate.path.clone()),
        ProjectObservationKind::BinaryContentsNoSymlinks => {
            preview::Dependency::binary_contents_no_symlinks(candidate.path.clone())
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Input(message) => formatter.write_str(message),
            Self::Server(source) => source.fmt(formatter),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use adocweave_project::{
        ProjectAuthority, ProjectConfigOverrides, ProjectConfigSelection, ProjectLimits,
        ProjectPurpose, ProjectTarget,
    };

    use super::*;

    fn slides_request(root: &Path) -> ProjectRequest {
        ProjectRequest {
            targets: vec![ProjectTarget::Path(PathBuf::from("talk.adoc"))],
            sources: Vec::new(),
            config: ProjectConfigSelection::Discover,
            overrides: ProjectConfigOverrides::default(),
            purpose: ProjectPurpose::Render { stylesheets: false },
            authority: ProjectAuthority::open(root, [root.to_owned()]).unwrap(),
            limits: ProjectLimits::default(),
        }
    }

    #[test]
    fn html_preview_preserves_analysis_order_and_diagnostic_fields() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let source = "Text.  \n\n[#duplicate]\n== First\n\n[#duplicate]\n== Second\n";
        std::fs::write(root.join("talk.adoc"), source).unwrap();
        let request = ProjectRequest {
            purpose: ProjectPurpose::Preview,
            ..slides_request(root)
        };
        let page = build(request, &[], &CancellationToken::new()).unwrap();
        let records: Vec<serde_json::Value> = serde_json::from_str(&page.diagnostics).unwrap();

        let analysis = adocweave_core::Engine::new(Default::default())
            .analyze(source)
            .unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["code"], "trailing-whitespace");
        assert_eq!(records[1]["code"], "duplicate-anchor");
        assert_eq!(analysis.diagnostics().len(), records.len());
        for ((record, diagnostic), location) in records
            .iter()
            .zip(analysis.diagnostics())
            .zip(["1:6", "6:3"])
        {
            let mut expected = serde_json::to_value(diagnostic).unwrap();
            expected["message"] = format!(
                "talk.adoc:{location}: {}[{}]: {}",
                diagnostic.severity.as_str(),
                diagnostic.code.as_str(),
                diagnostic.message
            )
            .into();
            assert_eq!(record, &expected);
        }
    }

    #[test]
    fn html_preview_uses_the_included_files_original_local_target_position() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"localTargets":{"enabled":true,"projectRoot":"."}}}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("talk.adoc"),
            "= Talk\n\n== First slide\n\ninclude::part.adoc[]\n",
        )
        .unwrap();
        std::fs::write(root.join("part.adoc"), "本文 xref:missing.adoc[]\n").unwrap();
        let request = ProjectRequest {
            purpose: ProjectPurpose::Preview,
            ..slides_request(root)
        };
        let text = build(request, &[], &CancellationToken::new())
            .unwrap()
            .diagnostics;
        assert!(
            text.contains("include:part.adoc:1:13: error[local-target-missing]"),
            "{text}"
        );
    }

    fn public_slide_build(root: &Path, data: &SlidesData) -> preview::Build {
        let helper =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/slides-helper/bin.mjs");
        build_with_slides(
            slides_request(root),
            &[],
            Some(SlideOptions {
                audience: Audience::Public,
                helper: Some(&helper),
                data,
            }),
            &CancellationToken::new(),
        )
        .unwrap()
    }

    #[test]
    fn initial_macro_json_and_protocol_errors_are_repairable_and_note_only_files_are_unwatched() {
        let root = tempfile::tempdir().unwrap();
        let document = root.path().join("talk.adoc");
        let macros = root.path().join("macros.json");
        let visible = "= Talk\n\n== Body\n\nlatexmath:[\\R]\n";
        let data = SlidesData {
            math_macros: Some(PathBuf::from("macros.json")),
            ..Default::default()
        };
        for (invalid, expected) in [
            ("[{", "invalid math macro JSON"),
            (
                r#"[{"name":"R","definition":"\\mathbb{R}","arguments":99}]"#,
                "helper-protocol",
            ),
        ] {
            std::fs::write(&document, visible).unwrap();
            std::fs::write(&macros, invalid).unwrap();
            let failed = public_slide_build(root.path(), &data);
            assert!(failed.html().contains("Preview error"), "{}", failed.html());
            assert!(failed.has_dependency(&macros));
            assert!(
                failed.diagnostics.contains(expected),
                "{}",
                failed.diagnostics
            );

            std::fs::write(&macros, r#"[{"name":"R","definition":"\\mathbb{R}"}]"#).unwrap();
            let repaired = public_slide_build(root.path(), &data);
            assert!(repaired.has_dependency(&macros));
            assert!(
                repaired.html().contains("math-rendered"),
                "{}",
                repaired.html()
            );
            assert!(!repaired.html().contains("Preview error"));

            std::fs::write(
                &document,
                "= Talk\n\n== Body\n\nPublic.\n\n[.notes]\n--\nlatexmath:[\\R]\n--\n",
            )
            .unwrap();
            std::fs::write(&macros, invalid).unwrap();
            let note_only = public_slide_build(root.path(), &data);
            assert!(note_only.html().contains("Public."));
            assert!(!note_only.html().contains("Preview error"));
            assert!(!note_only.has_dependency(&macros));
            assert!(!note_only.html().contains("math-rendered"));
        }
    }

    #[test]
    fn initial_csl_json_and_xml_errors_are_repairable_and_note_only_files_are_unwatched() {
        let root = tempfile::tempdir().unwrap();
        let document = root.path().join("talk.adoc");
        let resources = [
            ("references.json", r#"[{"id":"result","title":"Result"}]"#),
            (
                "style.csl",
                include_str!("../../../../packages/slides-helper/fixtures/numeric.csl"),
            ),
            (
                "locale.xml",
                include_str!("../../../../packages/slides-helper/fixtures/locale-en-US.xml"),
            ),
        ];
        let data = SlidesData {
            bibliography: Some(PathBuf::from("references.json")),
            csl_style: Some(PathBuf::from("style.csl")),
            csl_locale: Some(PathBuf::from("locale.xml")),
            ..Default::default()
        };
        for (invalid_file, expected) in [
            ("references.json", "invalid bibliography JSON"),
            ("style.csl", "invalid style XML"),
            ("locale.xml", "invalid locale XML"),
        ] {
            std::fs::write(&document, "= Talk\n\n== Body\n\ncite:[result].\n").unwrap();
            for (file, valid) in resources {
                std::fs::write(root.path().join(file), valid).unwrap();
            }
            let invalid_path = root.path().join(invalid_file);
            std::fs::write(&invalid_path, "malformed [<").unwrap();
            let failed = public_slide_build(root.path(), &data);
            assert!(failed.html().contains("Preview error"), "{}", failed.html());
            assert!(failed.has_dependency(&invalid_path));
            assert!(
                failed.diagnostics.contains(expected),
                "{}",
                failed.diagnostics
            );

            let valid = resources
                .iter()
                .find(|(file, _)| *file == invalid_file)
                .unwrap()
                .1;
            std::fs::write(&invalid_path, valid).unwrap();
            let repaired = public_slide_build(root.path(), &data);
            assert!(
                !repaired.html().contains("Preview error"),
                "{}",
                repaired.html()
            );
            assert!(repaired.html().contains("slides-body-references"));
            for (file, _) in resources {
                assert!(repaired.has_dependency(&root.path().join(file)), "{file}");
            }

            std::fs::write(
                &document,
                "= Talk\n\n== Body\n\nPublic.\n\n[.notes]\n--\ncite:[result].\n--\n",
            )
            .unwrap();
            for (file, _) in resources {
                std::fs::write(root.path().join(file), "malformed [<").unwrap();
            }
            let note_only = public_slide_build(root.path(), &data);
            assert!(
                !note_only.html().contains("Preview error"),
                "{}",
                note_only.html()
            );
            assert!(note_only.html().contains("Public."));
            assert!(!note_only.html().contains("slides-body-references"));
            for (file, _) in resources {
                assert!(!note_only.has_dependency(&root.path().join(file)), "{file}");
            }
        }
    }

    #[test]
    fn csl_defaults_watch_only_bibliography_and_explicit_overrides() {
        let root = tempfile::tempdir().unwrap();
        let bibliography = root.path().join("references.json");
        let style = root.path().join("style.csl");
        let locale = root.path().join("locale.xml");
        std::fs::write(
            root.path().join("talk.adoc"),
            "= Talk\n\n== Slide\n\ncite:[work].\n",
        )
        .unwrap();
        std::fs::write(&bibliography, r#"[{"id":"work","title":"Visible work"}]"#).unwrap();
        std::fs::write(&style, include_str!("../../assets/slides/default.csl")).unwrap();
        std::fs::write(
            &locale,
            include_str!("../../assets/slides/locale-en-US.xml"),
        )
        .unwrap();
        for (use_style, use_locale) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let data = SlidesData {
                bibliography: Some(PathBuf::from("references.json")),
                csl_style: use_style.then(|| PathBuf::from("style.csl")),
                csl_locale: use_locale.then(|| PathBuf::from("locale.xml")),
                ..Default::default()
            };
            let build = public_slide_build(root.path(), &data);
            assert!(
                !build.html().contains("Preview error"),
                "{}",
                build.diagnostics
            );
            assert!(build.html().contains("Visible work"));
            assert!(build.has_dependency(&bibliography));
            assert_eq!(build.has_dependency(&style), use_style);
            assert_eq!(build.has_dependency(&locale), use_locale);
        }
        std::fs::write(
            root.path().join("talk.adoc"),
            "= Talk\n\n== Slide\n\nVisible.\n\n[.notes]\n--\ncite:[work].\n--\n",
        )
        .unwrap();
        std::fs::remove_file(&bibliography).unwrap();
        let data = SlidesData {
            bibliography: Some(PathBuf::from("references.json")),
            ..Default::default()
        };
        let build = public_slide_build(root.path(), &data);
        assert!(
            !build.html().contains("Preview error"),
            "{}",
            build.diagnostics
        );
        assert!(!build.has_dependency(&bibliography));
        assert!(!build.html().contains("slides-body-references"));
    }

    #[test]
    fn a_missing_single_csl_override_is_watched_until_repaired() {
        for (filename, xml, style_override) in [
            (
                "style.csl",
                include_str!("../../assets/slides/default.csl"),
                true,
            ),
            (
                "locale.xml",
                include_str!("../../assets/slides/locale-en-US.xml"),
                false,
            ),
        ] {
            let root = tempfile::tempdir().unwrap();
            std::fs::write(
                root.path().join("talk.adoc"),
                "= Talk\n\n== Slide\n\ncite:[work].\n",
            )
            .unwrap();
            std::fs::write(
                root.path().join("references.json"),
                r#"[{"id":"work","title":"Repaired work"}]"#,
            )
            .unwrap();
            let data = SlidesData {
                bibliography: Some(PathBuf::from("references.json")),
                csl_style: style_override.then(|| PathBuf::from(filename)),
                csl_locale: (!style_override).then(|| PathBuf::from(filename)),
                ..Default::default()
            };
            let path = root.path().join(filename);
            let missing = public_slide_build(root.path(), &data);
            assert!(missing.html().contains("Preview error"));
            assert!(missing.has_dependency(&path));
            std::fs::write(&path, "<invalid").unwrap();
            let invalid = public_slide_build(root.path(), &data);
            assert!(invalid.html().contains("Preview error"));
            assert!(invalid.has_dependency(&path));
            std::fs::write(&path, xml).unwrap();
            let repaired = public_slide_build(root.path(), &data);
            assert!(
                !repaired.html().contains("Preview error"),
                "{}",
                repaired.diagnostics
            );
            assert!(repaired.html().contains("Repaired work"));
            assert!(repaired.has_dependency(&path));
        }
    }

    #[test]
    fn preview_respects_analysis_rules_once_in_html_and_slides() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("talk.adoc"), "= A\n\n== A slide\n\n<<missing>>\n").unwrap();
        for (rule, count) in [
            (serde_json::json!({}), 1),
            (serde_json::json!({"enabled":false}), 0),
            (serde_json::json!({"severity":"error"}), 1),
        ] {
            let config = serde_json::json!({"schemaVersion":3,
                "settings":{"lint":{"rules":{"unresolved-cross-reference":rule}}}});
            std::fs::write(root.join(".adocweave.json"), config.to_string()).unwrap();
            let request = ProjectRequest {
                purpose: ProjectPurpose::Preview,
                ..slides_request(root)
            };
            let html = build(request, &[], &CancellationToken::new()).unwrap();
            let slides = public_slide_build(root, &SlidesData::default());
            for result in [&html, &slides] {
                let diagnostics: Vec<serde_json::Value> =
                    serde_json::from_str(&result.diagnostics).unwrap();
                assert_eq!(diagnostics.len(), count, "{rule}: {diagnostics:?}");
                if count > 0 {
                    assert_eq!(diagnostics[0]["code"], "unresolved-cross-reference");
                    assert_eq!(
                        diagnostics[0]["severity"],
                        rule["severity"].as_str().unwrap_or("warning")
                    );
                }
            }
        }
    }

    #[test]
    fn html_retries_when_a_missing_authorized_root_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("talk.adoc"), "Body.\n").unwrap();
        std::fs::write(
            root.join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["figures"]}}}"#,
        )
        .unwrap();
        let request = ProjectRequest {
            purpose: ProjectPurpose::Preview,
            ..slides_request(root)
        };
        let watch = PreviewWatchAccess::from_authority(&request.authority);
        let mut failed = build(request.clone(), &[], &CancellationToken::new()).unwrap();
        let poll = |b: &mut preview::Build| b.changed(&mut |paths| watch.snapshot(paths));
        assert!(!poll(&mut failed));
        std::fs::create_dir(root.join("figures")).unwrap();
        assert!(poll(&mut failed));
        let repaired = build(request, &[], &CancellationToken::new()).unwrap();
        assert!(
            repaired.html().contains("Body."),
            "{}",
            repaired.diagnostics
        );
    }

    #[test]
    fn public_preview_never_opens_or_watches_note_only_images_and_data_flags() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"localTargets":{"enabled":true,"projectRoot":"."}}}"#,
        )
        .unwrap();
        std::fs::write(root.path().join("talk.adoc"), "= Public\n\n== Visible\n\nBody.\n\n[.notes]\n--\nstem:[x+y] cite:[private]\n\nimage::private.svg[]\n--\n").unwrap();
        let data = SlidesData {
            bibliography: Some(PathBuf::from("missing.json")),
            csl_style: Some(PathBuf::from("missing.csl")),
            csl_locale: Some(PathBuf::from("missing.xml")),
            math_macros: Some(PathBuf::from("missing-macros.json")),
        };
        let build = build_with_slides(
            slides_request(root.path()),
            &[],
            Some(SlideOptions {
                audience: Audience::Public,
                helper: Some(Path::new("missing-helper")),
                data: &data,
            }),
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(build.html().contains("Body."), "{}", build.html());
        assert!(!build.html().contains("private"));
        assert!(build.html().contains("assets/preview.js"));
        for path in [
            "private.svg",
            "missing.json",
            "missing.csl",
            "missing.xml",
            "missing-macros.json",
        ] {
            assert!(!build.has_dependency(&root.path().join(path)), "{path}");
        }
    }

    #[test]
    fn a_failed_image_batch_keeps_css_and_earlier_reads_in_the_retry_set() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |name: &str, value: &str| std::fs::write(root.join(name), value).unwrap();
        write(
            ".adocweave.json",
            r#"{"schemaVersion":3,"project":{"stylesheetFiles":["theme.css"]}}"#,
        );
        write("theme.css", "p {color: red}");
        write(
            "talk.adoc",
            concat!(
                "= Talk\n\n== Figures\n\n",
                "image::a.png[A]\n\nimage::b.png[B]\n\n",
                "[.notes]\n--\nimage::private.png[Private]\n--\n",
            ),
        );
        let image = b"\x89PNG\r\n\x1a\n";
        std::fs::write(root.join("a.png"), image).unwrap();
        let data = SlidesData::default();
        let watch = PreviewWatchAccess::from_authority(&slides_request(root).authority);
        let poll = |build: &mut preview::Build| build.changed(&mut |paths| watch.snapshot(paths));
        let mut failed = public_slide_build(root, &data);
        assert!(failed.html().contains("Preview error"));
        assert!(failed.has_dependency(&root.join("theme.css")));
        assert!(failed.has_dependency(&root.join("a.png")));
        assert!(failed.has_dependency(&root.join("b.png")));
        assert!(!failed.has_dependency(&root.join("private.png")));
        assert!(!poll(&mut failed));
        write("theme.css", "p {color: tan}");
        assert!(poll(&mut failed));
        assert!(!poll(&mut failed));
        std::fs::write(root.join("b.png"), image).unwrap();
        assert!(poll(&mut failed));
        let repaired = public_slide_build(root, &data);
        assert_eq!(
            repaired.html().matches(".png\"").count(),
            2,
            "{}",
            repaired.diagnostics
        );
        assert!(!repaired.html().contains("private.png"));
    }

    #[test]
    fn a_missing_image_prevents_helper_execution_and_keeps_helper_inputs_watched() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("talk.adoc"),
            "= Talk\n\n== Slide\n\nlatexmath:[x]\n\nimage::missing.png[Figure]\n",
        )
        .unwrap();
        std::fs::write(root.join("macros.json"), "[]").unwrap();
        let data = SlidesData {
            math_macros: Some("macros.json".into()),
            ..Default::default()
        };
        let failed = build_with_slides(
            slides_request(root),
            &[],
            Some(SlideOptions {
                audience: Audience::Public,
                helper: Some(Path::new("nonexistent-helper")),
                data: &data,
            }),
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(
            failed.diagnostics.contains("missing.png"),
            "{}",
            failed.diagnostics
        );
        assert!(!failed.diagnostics.contains("nonexistent-helper"));
        assert!(failed.has_dependency(&root.join("macros.json")));
        assert!(failed.has_dependency(&root.join("missing.png")));
    }

    #[test]
    fn creating_an_authorized_image_directory_retries_an_initial_failure() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["figures"]}}}"#,
        )
        .unwrap();
        std::fs::write(
            root.join("talk.adoc"),
            "= Talk\n\n== Slide\n\nimage::figures/a.png[A]\n",
        )
        .unwrap();
        let data = SlidesData::default();
        let mut failed = public_slide_build(root, &data);
        assert!(
            failed.html().contains("Preview error"),
            "{}",
            failed.diagnostics
        );
        let watch = PreviewWatchAccess::from_authority(&slides_request(root).authority);
        let poll = |build: &mut preview::Build| build.changed(&mut |paths| watch.snapshot(paths));
        assert!(!poll(&mut failed));
        std::fs::create_dir(root.join("figures")).unwrap();
        std::fs::write(root.join("figures/a.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        assert!(poll(&mut failed), "{}", failed.diagnostics);
        let repaired = public_slide_build(root, &data);
        assert!(
            repaired.html().contains(".png\""),
            "{}",
            repaired.diagnostics
        );
    }

    #[test]
    fn initial_missing_visible_image_is_watched_and_can_be_repaired() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("talk.adoc"),
            "= Talk\n\n== Figure\n\nimage::figure.svg[]\n",
        )
        .unwrap();
        let data = SlidesData::default();
        let options = Some(SlideOptions {
            audience: Audience::Presenter,
            helper: None,
            data: &data,
        });
        let failed = build_with_slides(
            slides_request(root.path()),
            &[],
            options,
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(failed.html().contains("Preview error"));
        assert!(failed.has_dependency(&root.path().join("figure.svg")));
        std::fs::write(root.path().join("figure.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"20\" height=\"20\"><rect width=\"20\" height=\"20\" fill=\"blue\"/></svg>").unwrap();
        let repaired = build_with_slides(
            slides_request(root.path()),
            &[],
            options,
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(repaired.html().contains(".svg\""));
        assert!(!repaired.html().contains("Preview error"));
    }

    #[test]
    fn local_css_errors_are_repairable_and_edits_update_the_content_addressed_link() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join("talk.adoc"),
            "= Talk\n\n== Body\n\nText.\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"stylesheetFiles":["theme.css"]}}"#,
        )
        .unwrap();
        let css = root.path().join("theme.css");
        std::fs::write(&css, [255]).unwrap();
        let data = SlidesData::default();
        let options = Some(SlideOptions {
            audience: Audience::Presenter,
            helper: None,
            data: &data,
        });
        let failed = build_with_slides(
            slides_request(root.path()),
            &[],
            options,
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(failed.has_dependency(&css));
        assert!(failed.html().contains("must be UTF-8"));
        std::fs::write(&css, ".reveal { color: red; }").unwrap();
        let red = build_with_slides(
            slides_request(root.path()),
            &[],
            options,
            &CancellationToken::new(),
        )
        .unwrap();
        std::fs::write(&css, ".reveal { color: blue; }").unwrap();
        let blue = build_with_slides(
            slides_request(root.path()),
            &[],
            options,
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(red.has_dependency(&css) && blue.has_dependency(&css));
        assert_ne!(red.html(), blue.html());
        assert!(!blue.html().contains("Preview error"));
    }

    #[test]
    fn slide_render_errors_in_included_source_keep_the_original_location() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"resources":{"include":true}}}"#,
        )
        .unwrap();
        std::fs::write(
            root.path().join("talk.adoc"),
            "= Talk\n\n== Body\n\ninclude::part.adoc[]\n",
        )
        .unwrap();
        std::fs::write(
            root.path().join("part.adoc"),
            "[%step]\nUnsupported stepped paragraph.\n",
        )
        .unwrap();
        let data = SlidesData::default();
        let build = build_with_slides(
            slides_request(root.path()),
            &[],
            Some(SlideOptions {
                audience: Audience::Presenter,
                helper: None,
                data: &data,
            }),
            &CancellationToken::new(),
        )
        .unwrap();
        assert!(
            build.diagnostics.contains("include:part.adoc:"),
            "{}",
            build.diagnostics
        );
        assert!(
            build.diagnostics.contains("slides-invalid-step"),
            "{}",
            build.diagnostics
        );
    }

    #[test]
    fn one_build_uses_one_project_request_for_all_resources() {
        let root = tempfile::tempdir().expect("project root");
        std::fs::write(
            root.path().join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"resources":{"include":true},"localTargets":{"enabled":true,"projectRoot":"."},"stylesheetFiles":["configured.css"]}}"#,
        )
        .expect("configuration");
        std::fs::write(
            root.path().join("manual.adoc"),
            "include::part.adoc[]\nxref:target.adoc[target]\n",
        )
        .expect("document");
        std::fs::write(root.path().join("part.adoc"), "included\n").expect("include");
        std::fs::write(root.path().join("configured.css"), "body{}\n").expect("stylesheet");
        std::fs::write(root.path().join("target.adoc"), "target\n").expect("local target");
        let authority = ProjectAuthority::open(root.path(), [root.path().to_owned()])
            .expect("project authority");
        let request = ProjectRequest {
            targets: vec![ProjectTarget::Path(PathBuf::from("manual.adoc"))],
            sources: Vec::new(),
            config: ProjectConfigSelection::Discover,
            overrides: ProjectConfigOverrides::default(),
            purpose: ProjectPurpose::Preview,
            authority,
            limits: ProjectLimits::default(),
        };
        let build = build(request, &[], &CancellationToken::new()).expect("preview build");
        assert!(build.html().contains("included"), "{}", build.html());
        assert!(build.html().contains("body{}"), "{}", build.html());
        assert_eq!(build.dependency_count(), 6);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn project_and_watcher_keep_their_opened_root_after_namespace_replacement() {
        let parent = tempfile::tempdir().expect("temporary parent");
        let root = parent.path().join("workspace");
        std::fs::create_dir(&root).expect("workspace");
        let config = root.join(".adocweave.json");
        let document = root.join("manual.adoc");
        let include = root.join("part.adoc");
        let stylesheet = root.join("theme.css");
        std::fs::write(
            &config,
            r#"{"schemaVersion":3,"project":{"resources":{"include":true},"stylesheetFiles":["theme.css"]}}"#,
        )
        .expect("configuration");
        std::fs::write(&document, "include::part.adoc[]\n").expect("document");
        std::fs::write(&include, "TRUSTED_INCLUDE\n").expect("include");
        std::fs::write(&stylesheet, "/* TRUSTED_STYLE */\n").expect("stylesheet");
        let authority = ProjectAuthority::open(&root, [root.clone()]).expect("project authority");
        let watch = PreviewWatchAccess::from_authority(&authority);
        let request = ProjectRequest {
            targets: vec![ProjectTarget::Path(PathBuf::from("manual.adoc"))],
            sources: Vec::new(),
            config: ProjectConfigSelection::Discover,
            overrides: ProjectConfigOverrides::default(),
            purpose: ProjectPurpose::Preview,
            authority,
            limits: ProjectLimits::default(),
        };
        let displaced = parent.path().join("opened-workspace");
        std::fs::rename(&root, &displaced).expect("displace workspace");
        std::fs::create_dir(&root).expect("replacement workspace");
        std::fs::write(&config, r#"{"schemaVersion":3}"#).expect("replacement configuration");
        std::fs::write(&document, "OUTSIDE_DOCUMENT\n").expect("replacement document");
        std::fs::write(&include, "OUTSIDE_INCLUDE\n").expect("replacement include");
        std::fs::write(&stylesheet, "/* OUTSIDE_STYLE */\n").expect("replacement stylesheet");

        let snapshots = watch.snapshot(&[
            preview::Dependency::contents_no_symlinks(document.clone()),
            preview::Dependency::contents_no_symlinks(include.clone()),
            preview::Dependency::contents_no_symlinks(stylesheet.clone()),
        ]);
        assert_eq!(
            snapshots.get(&preview::Dependency::contents_no_symlinks(document.clone())),
            Some(&preview::Fingerprint::from_loaded_bytes(
                b"include::part.adoc[]\n"
            ))
        );
        assert_eq!(
            snapshots.get(&preview::Dependency::contents_no_symlinks(include.clone())),
            Some(&preview::Fingerprint::from_loaded_bytes(
                b"TRUSTED_INCLUDE\n"
            ))
        );
        assert_eq!(
            snapshots.get(&preview::Dependency::contents_no_symlinks(
                stylesheet.clone()
            )),
            Some(&preview::Fingerprint::from_loaded_bytes(
                b"/* TRUSTED_STYLE */\n"
            ))
        );
        let build = build(request, &[], &CancellationToken::new()).expect("preview build");
        assert!(build.html().contains("TRUSTED_INCLUDE"), "{}", build.html());
        assert!(build.html().contains("TRUSTED_STYLE"), "{}", build.html());
        assert!(!build.html().contains("OUTSIDE"), "{}", build.html());

        std::fs::remove_dir_all(&root).expect("remove replacement workspace");
        std::fs::rename(displaced, &root).expect("restore workspace");
    }

    #[test]
    fn invalid_configuration_failure_retains_its_observation() {
        let root = tempfile::tempdir().expect("project root");
        let config = root.path().join(".adocweave.json");
        std::fs::write(&config, "{invalid JSON\n").expect("configuration");
        std::fs::write(root.path().join("manual.adoc"), "text\n").expect("document");
        let authority = ProjectAuthority::open(root.path(), [root.path().to_owned()])
            .expect("project authority");
        let request = ProjectRequest {
            targets: vec![ProjectTarget::Path(PathBuf::from("manual.adoc"))],
            sources: Vec::new(),
            config: ProjectConfigSelection::Discover,
            overrides: ProjectConfigOverrides::default(),
            purpose: ProjectPurpose::Preview,
            authority,
            limits: ProjectLimits::default(),
        };
        let build =
            build(request, &[], &CancellationToken::new()).expect("recoverable preview failure");
        assert!(build.html().contains("Preview error"));
        assert!(build.has_dependency(&config));
    }

    #[test]
    fn cancelled_project_request_is_not_turned_into_an_error_page() {
        let root = tempfile::tempdir().expect("project root");
        std::fs::write(root.path().join("manual.adoc"), "text\n").expect("document");
        let authority = ProjectAuthority::open(root.path(), [root.path().to_owned()])
            .expect("project authority");
        let request = ProjectRequest {
            targets: vec![ProjectTarget::Path(PathBuf::from("manual.adoc"))],
            sources: Vec::new(),
            config: ProjectConfigSelection::Disabled,
            overrides: ProjectConfigOverrides::default(),
            purpose: ProjectPurpose::Preview,
            authority,
            limits: ProjectLimits::default(),
        };
        let cancellation = CancellationToken::new();
        cancellation.cancel();
        assert!(build(request, &[], &cancellation).is_err());
    }

    #[test]
    fn preview_template_rejects_directory_selection_before_starting_the_server() {
        let root = tempfile::tempdir().expect("project root");
        let authority = ProjectAuthority::open(root.path(), [root.path().to_owned()])
            .expect("project authority");
        let request = ProjectRequest {
            targets: vec![ProjectTarget::Directory(PathBuf::from("."))],
            sources: Vec::new(),
            config: ProjectConfigSelection::Disabled,
            overrides: ProjectConfigOverrides::default(),
            purpose: ProjectPurpose::Preview,
            authority,
            limits: ProjectLimits::default(),
        };

        assert!(matches!(
            preview_request(request),
            Err(Error::Input(message)) if message == "preview requires exactly one AsciiDoc file"
        ));
    }
}
