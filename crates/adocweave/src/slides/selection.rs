//! Select the work allowed for this audience before opening any external files.

use adocweave_core::Analysis;
use adocweave_core::output::diagnostics::Diagnostic;
use adocweave_core::output::html::{HtmlSlidePlan, HtmlSlideScope};
use adocweave_core::resolution::{ReferenceKey, ResourceReference};
use adocweave_core::semantic::{self, Inline, SemanticNode};
use adocweave_project::slides::{problem, unsupported_fragment_name};
use std::collections::BTreeSet;

use super::Audience;
use super::helper::{self, HostResult, Scope, SelectedContent, protocol::Scopes};
use crate::arguments::SlidesData;

pub(super) struct Selected<'a> {
    pub content: Scopes<SelectedContent<'a>>,
    pub images: Vec<(&'a ResourceReference, Scope)>,
    pub use_csl: bool,
}

pub(super) fn select<'a>(
    analysis: &'a Analysis,
    plan: &HtmlSlidePlan<'_>,
    audience: Audience,
    data: &SlidesData,
    diagnostics: &mut Vec<Diagnostic>,
) -> HostResult<Selected<'a>> {
    let visible_scope = |range| match plan.scope_of(range) {
        Some(HtmlSlideScope::Body) => Some(Scope::Body),
        Some(HtmlSlideScope::Notes) if audience == Audience::Presenter => Some(Scope::Notes),
        _ => None,
    };
    check_references(analysis, plan, diagnostics);
    semantic::walk(analysis.document(), |node| {
        if let SemanticNode::Inline(Inline::Text(text)) = node
            && visible_scope(text.range).is_some()
        {
            check_inline_steps(analysis, text.range, diagnostics);
        }
    });
    let content = helper::selected_content(analysis, visible_scope)?;
    let external_csl =
        data.bibliography.is_some() || data.csl_style.is_some() || data.csl_locale.is_some();
    check_bibliography(
        analysis,
        plan,
        &content,
        audience,
        external_csl,
        diagnostics,
    );
    let images = analysis
        .resources()
        .iter()
        .filter_map(|reference| {
            visible_scope(reference.owner_range()).map(|scope| (reference, scope))
        })
        .collect();
    Ok(Selected {
        use_csl: external_csl
            && content
                .iter()
                .into_iter()
                .any(|(_, scope)| !scope.citations.is_empty()),
        content,
        images,
    })
}

fn check_references(
    analysis: &Analysis,
    plan: &HtmlSlidePlan<'_>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let note_targets = analysis
        .document()
        .reference_targets()
        .iter()
        .filter(|target| plan.scope_of(target.target_range) == Some(HtmlSlideScope::Notes))
        .map(|target| &target.id)
        .collect::<BTreeSet<_>>();
    for reference in analysis
        .references()
        .iter()
        .filter(|reference| plan.scope_of(reference.range) == Some(HtmlSlideScope::Body))
    {
        if let Some(ReferenceKey::Local { anchor }) = &reference.target
            && note_targets.contains(anchor)
        {
            problem(
                diagnostics,
                "slides-note-only-reference",
                "slide body cannot reference a target defined only in presenter notes",
                reference.range,
            );
        }
    }
}

fn check_inline_steps(
    analysis: &Analysis,
    range: adocweave_core::text::TextRange,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let raw = analysis
        .source_document()
        .text(range)
        .expect("inline range lies in the document");
    for (offset, _) in raw.match_indices('[') {
        if offset > 0 && raw.as_bytes()[offset - 1] == b'\\' {
            continue;
        }
        let Some(end) = raw[offset..].find(']') else {
            continue;
        };
        let marker = &raw[offset + 1..offset + end];
        let after = range.start().to_usize() + offset + end + 1;
        if analysis.source().as_bytes().get(after) == Some(&b'#')
            && marker
                .strip_prefix(['.', '%'])
                .is_some_and(unsupported_fragment_name)
        {
            problem(
                diagnostics,
                "slides-inline-step",
                "inline fragment presentation is not supported",
                range,
            );
        }
    }
}

fn check_bibliography(
    analysis: &Analysis,
    plan: &HtmlSlidePlan<'_>,
    selected: &Scopes<SelectedContent<'_>>,
    audience: Audience,
    external_csl: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut body_entries = BTreeSet::new();
    let mut note_entries = BTreeSet::new();
    for entry in analysis
        .macros()
        .iter()
        .filter(|node| node.kind == semantic::StandardMacroKind::BibliographyAnchor)
    {
        match plan.scope_of(entry.range) {
            Some(HtmlSlideScope::Body) => body_entries.insert(entry.target.as_str()),
            Some(HtmlSlideScope::Notes) if !external_csl || audience == Audience::Presenter => {
                note_entries.insert(entry.target.as_str())
            }
            _ => continue,
        };
        if external_csl {
            problem(
                diagnostics,
                "slides-bibliography-mode-conflict",
                "hand-written bibliography entries cannot be combined with CSL options; choose one bibliography mode",
                entry.range,
            );
        }
    }
    if !external_csl {
        for (scope, content) in selected.iter() {
            for citation in &content.citations {
                let mut missing =
                    citation
                        .keys
                        .iter()
                        .map(|key| key.value.as_str())
                        .filter(|key| {
                            !(body_entries.contains(key)
                                || scope == Scope::Notes && note_entries.contains(key))
                        });
                if missing.clone().any(|key| note_entries.contains(key)) {
                    problem(
                        diagnostics,
                        "slides-note-only-reference",
                        "slide body cannot reference a bibliography entry defined only in presenter notes",
                        citation.range,
                    );
                } else if missing.next().is_some() {
                    problem(
                        diagnostics,
                        "slides-citation-data-required",
                        "unresolved citation key: supply --bibliography to use CSL citations",
                        citation.range,
                    );
                }
            }
        }
    }
}
