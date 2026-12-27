//! HTML output backend.
//!
//! This module depends on the output-neutral semantic AST. The parser and AST
//! do not depend on this module, so additional output backends can consume the
//! same document without changing parsing behavior.

mod blocks;
mod body;
mod generated_bibliography;
mod head;
mod plan;
mod regions;
mod safe;
mod slide_catalogs;

pub use regions::{HtmlRegionError, HtmlRegionSelection, HtmlRegions, render_regions};
pub use regions::{HtmlSlideContent, HtmlSlideRegions, render_slide_regions};
pub use slide_catalogs::{HtmlSlidePlan, HtmlSlideScope, HtmlSlideSelections};

use std::collections::{BTreeMap, BTreeSet};

use crate::block_model::{AstBlock, AstDocument, Heading, HeadingKind, Paragraph, Unsupported};
use crate::diagnostic::{Diagnostic, DiagnosticCode, DiagnosticId, Severity};
use crate::document::HeadingId;
use crate::inline_model::Inline;
use crate::render::{RenderInputProblemKind, RenderInputUsage, RenderInputs};
use crate::url::{ActiveUrlPolicy, UrlProvenance};
use blocks::*;
use body::{BlockWriter, RenderScope, classes, passive, source_language_class};

#[cfg(test)]
use safe::{ALLOWED_ATTRIBUTES, ALLOWED_CLASSES, ALLOWED_ELEMENTS};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HtmlDocumentMode {
    Fragment,
    Complete,
}

/// First HTML heading level for authored sections, parts and discrete headings.
/// The document title and slide containers keep their own heading levels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SectionHeadingLevel {
    #[default]
    H1,
    H2,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ExternalLinkPresentation {
    #[default]
    SameContext,
    NewContext {
        noreferrer: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum UnknownSourceLanguage {
    #[default]
    PreserveSanitized,
    OmitClass,
    Diagnostic,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SourceLanguagePolicy {
    /// `None` accepts every safely normalized language. `Some` is an allowlist.
    pub allowed: Option<BTreeSet<String>>,
    pub unknown: UnknownSourceLanguage,
}

impl SourceLanguagePolicy {
    pub fn allows(&self, language: &str) -> bool {
        self.allowed.as_ref().is_none_or(|allowed| {
            allowed
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(language))
        })
    }
}

/// Which block roles the host lets through to HTML as `role-<name>` classes.
///
/// A role is authored text, and a class reaches the host page's stylesheet, so
/// the document does not decide by itself which classes exist: the host lists
/// the roles its stylesheet knows. Everything else is dropped. The `lead`
/// paragraph role keeps its fixed `lead` class independently of this policy.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RolePolicy {
    /// Role names, written as in the document (`[.definition]` → `definition`).
    pub allowed: BTreeSet<String>,
    pub unknown: UnknownRole,
}

impl RolePolicy {
    /// Whether `role` is written as a safe class token and the host allows it.
    pub fn allows(&self, role: &str) -> bool {
        is_role_name(role) && self.allowed.contains(role)
    }
}

/// Roles are class tokens: ASCII letters, digits, `-`, and `_`, so a role can
/// never smuggle whitespace or markup into the `class` attribute.
pub fn is_role_name(role: &str) -> bool {
    !role.is_empty()
        && role
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum UnknownRole {
    /// Drop the role without a diagnostic; the usual choice for a host that
    /// styles nothing by role.
    #[default]
    Silent,
    /// Drop the role and report `role-not-allowed`, so authors learn which
    /// roles the host ignores.
    Diagnostic,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MathLanguagePolicy {
    /// An empty set disables every math language.
    pub allowed: BTreeSet<crate::inline_model::MathLanguage>,
}

impl Default for MathLanguagePolicy {
    fn default() -> Self {
        Self {
            allowed: [
                crate::inline_model::MathLanguage::Latex,
                crate::inline_model::MathLanguage::AsciiMath,
                crate::inline_model::MathLanguage::Typst,
            ]
            .into_iter()
            .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum UnresolvedReferencePresentation {
    #[default]
    Target,
    LabelOnly,
    Hidden,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceCapabilities {
    pub images: bool,
    pub media: bool,
}

impl Default for ResourceCapabilities {
    fn default() -> Self {
        Self {
            images: true,
            media: true,
        }
    }
}

/// A host-supplied stylesheet emitted into the complete document `<head>`.
/// Stylesheets are output configuration, never document input.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StylesheetSource {
    /// CSS text emitted inside a `<style>` element.
    Inline(String),
    /// Stylesheet URL emitted as `<link rel="stylesheet">` after the
    /// [`ActiveUrlPolicy`] revalidates it in the resolved-resource context.
    External(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StylesheetPolicy {
    /// Stylesheet sources emitted in host order. Duplicate sources are
    /// emitted once; rejected sources are skipped with a diagnostic.
    pub sources: Vec<StylesheetSource>,
    /// Upper bound in bytes for each inline CSS body.
    pub max_inline_bytes: u32,
    /// Upper bound in bytes for each stylesheet URL.
    pub max_url_bytes: u32,
    /// Upper bound on the number of emitted stylesheet sources.
    pub max_sources: u32,
}

impl Default for StylesheetPolicy {
    fn default() -> Self {
        Self {
            sources: Vec::new(),
            max_inline_bytes: 1_048_576,
            max_url_bytes: 2_048,
            max_sources: 16,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RenderPolicy {
    pub document_mode: HtmlDocumentMode,
    pub render_document_title: bool,
    /// Show bracketed labels at manual bibliography entries and their automatic references.
    pub bibliography_labels: bool,
    pub section_heading_level: SectionHeadingLevel,
    /// Enables the optional `kbd`, `btn`, and `menu` presentation macros.
    pub render_ui_macros: bool,
    /// Keep an explicit space before a macro after CJK text. Soft wraps still join.
    pub preserve_cjk_macro_space: bool,
    pub active_urls: ActiveUrlPolicy,
    pub external_links: ExternalLinkPresentation,
    pub source_languages: SourceLanguagePolicy,
    pub math_languages: MathLanguagePolicy,
    pub roles: RolePolicy,
    pub unresolved_references: UnresolvedReferencePresentation,
    pub resources: ResourceCapabilities,
    pub stylesheets: StylesheetPolicy,
}

impl Default for RenderPolicy {
    fn default() -> Self {
        Self {
            document_mode: HtmlDocumentMode::Fragment,
            render_document_title: true,
            bibliography_labels: false,
            section_heading_level: SectionHeadingLevel::default(),
            render_ui_macros: false,
            preserve_cjk_macro_space: false,
            active_urls: ActiveUrlPolicy::default(),
            external_links: ExternalLinkPresentation::default(),
            source_languages: SourceLanguagePolicy::default(),
            math_languages: MathLanguagePolicy::default(),
            roles: RolePolicy::default(),
            unresolved_references: UnresolvedReferencePresentation::default(),
            resources: ResourceCapabilities::default(),
            stylesheets: StylesheetPolicy::default(),
        }
    }
}

impl RenderPolicy {
    pub fn allows_url(&self, value: &str, context: UrlProvenance) -> bool {
        self.active_urls.allows(value, context)
    }

    pub fn classify_url(&self, value: &str, context: UrlProvenance) -> crate::url::UrlDecision {
        self.active_urls.classify(value, context)
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HtmlOutput {
    pub package_version: &'static str,
    pub html: String,
    pub diagnostics: Vec<Diagnostic>,
    pub document_attributes: BTreeMap<String, String>,
    pub heading_ids: Vec<HeadingId>,
}

/// Whether a rendering diagnostic belongs to a reference already checked by
/// the analyzer. When combining both reports, omit such rendering diagnostics
/// even if their lint rule was disabled or the analysis reached its limit.
/// Host resolution, footnote bodies and output URL checks remain independent.
pub fn checked_during_analysis(analysis: &crate::Analysis, diagnostic: &Diagnostic) -> bool {
    use crate::lint::{INVALID_CROSS_REFERENCE, UNRESOLVED_CROSS_REFERENCE};

    let code = diagnostic.code.as_str();
    if code != UNRESOLVED_CROSS_REFERENCE.as_str() && code != INVALID_CROSS_REFERENCE.as_str() {
        return false;
    }
    // Reference targets occur in source order, before any nested label text.
    let references = analysis.references();
    let Ok(index) = references.binary_search_by_key(&diagnostic.range, |r| r.target_range) else {
        return false;
    };
    match &references[index].target {
        Some(crate::reference::ReferenceKey::Local { .. }) => {
            code == UNRESOLVED_CROSS_REFERENCE.as_str()
        }
        None => code == INVALID_CROSS_REFERENCE.as_str(),
        _ => false,
    }
}

pub fn render(document: &crate::document::Document, policy: &RenderPolicy) -> HtmlOutput {
    render_with_inputs(document, policy, &RenderInputs::default())
}

pub fn render_with_inputs(
    document: &crate::document::Document,
    policy: &RenderPolicy,
    inputs: &RenderInputs,
) -> HtmlOutput {
    render_with_inputs_ast(document.inner(), policy, inputs)
}

pub(crate) fn render_with_inputs_ast(
    document: &AstDocument,
    policy: &RenderPolicy,
    inputs: &RenderInputs,
) -> HtmlOutput {
    let mut fragment = String::new();
    let document_attributes = document
        .attribute_environment()
        .values_at(document.header().end);
    let heading_ids = crate::document::generate_heading_ids_ast(document);
    let mut diagnostics = Vec::new();
    let generated_bibliography = generated_bibliography::prepare(
        inputs.generated_bibliography(),
        document,
        &mut diagnostics,
    );
    let mut input_usage = inputs.track_usage();
    {
        let mut inline_context = InlineRenderContext {
            policy,
            input_usage: &mut input_usage,
            diagnostics: &mut diagnostics,
            catalogs: document.catalogs(),
            identifiers: document.identifiers(),
            structure: document.structure(),
            presentation: document.presentation(),
            generated_bibliography: generated_bibliography.as_ref(),
            region: None,
            slides: None,
            slide: 0,
            footnote: None,
        };
        let body_plan = body::plan_body_traversal(document, policy);
        serialize_body_traversal(
            &mut fragment,
            document,
            &body_plan,
            policy,
            &mut inline_context,
        );
        if let Some(bibliography) = &generated_bibliography {
            generated_bibliography::render(&mut fragment, bibliography, policy);
        }
    }
    for problem in input_usage.finish() {
        let domain = problem.domain.as_str();
        let (code, message) = match problem.kind {
            RenderInputProblemKind::Duplicate => (
                "duplicate-render-input",
                format!("multiple {domain} resolutions have the same source range"),
            ),
            RenderInputProblemKind::Unused => (
                "unused-render-input",
                format!("{domain} resolution does not match a renderable {domain}"),
            ),
        };
        diagnostics.push(render_input_diagnostic(
            code,
            domain,
            &message,
            problem.range,
        ));
    }
    let document_head = head::plan_document_head(document, policy, &mut diagnostics);
    crate::diagnostic::sort_diagnostics(&mut diagnostics);

    let html = match document_head {
        Some(document_head) => {
            let head = head::serialize_document_head(&document_head);
            let mut html = String::from("<!doctype html>\n");
            BlockWriter::start(&mut html, "html", &[passive("lang", "")]);
            BlockWriter::line_break(&mut html);
            html.push_str(&head);
            BlockWriter::start(&mut html, "body", &[]);
            BlockWriter::line_break(&mut html);
            html.push_str(&fragment);
            BlockWriter::end(&mut html, "body");
            BlockWriter::line_break(&mut html);
            BlockWriter::end(&mut html, "html");
            BlockWriter::line_break(&mut html);
            html
        }
        None => fragment,
    };

    HtmlOutput {
        package_version: crate::VERSION,
        html,
        diagnostics,
        document_attributes,
        heading_ids,
    }
}

#[cfg(test)]
mod tests;
