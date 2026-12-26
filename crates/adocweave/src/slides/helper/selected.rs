//! Audience-selected source content and footnotes confined to their own scope.

use super::{HostError, HostResult, Scope, protocol::Scopes};
use adocweave_core::{
    Analysis,
    output::projection::{FormulaKind, FormulaProjection, formulas},
    semantic::{Citation, CitationKey, Inline, SemanticNode, StandardMacroKind, walk_inlines},
    text::TextRange,
};
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default)]
pub struct SelectedContent {
    pub equations: Vec<FormulaProjection>,
    pub citations: Vec<Citation>,
    pub stem_ranges: BTreeSet<TextRange>,
    pub footnote_equations: BTreeSet<TextRange>,
}

/// Keep placement separate from source location: a shared footnote is
/// displayed at its first occurrence, but diagnostics point to its definition.
#[derive(Default)]
struct Selection {
    equations: Vec<(TextRange, FormulaProjection)>,
    citations: Vec<(TextRange, Citation)>,
    footnotes: BTreeSet<TextRange>,
}

/// Every item belongs to a single visible scope, or is omitted entirely.
pub fn selected_content(
    analysis: &Analysis,
    scope: impl Fn(TextRange) -> Option<Scope>,
) -> HostResult<Scopes<SelectedContent>> {
    let mut selected = Scopes {
        body: Selection::default(),
        notes: Selection::default(),
    };
    for formula in formulas(analysis) {
        if let Some(owner) = scope(formula.source_range) {
            selected
                .get_mut(owner)
                .equations
                .push((formula.source_range, formula));
        }
    }
    for citation in analysis.citations() {
        if let Some(owner) = scope(citation.range) {
            selected
                .get_mut(owner)
                .citations
                .push((citation.range, citation.clone()));
        }
    }
    for node in analysis.macros() {
        if node.kind == StandardMacroKind::Footnote
            && let Some(owner) = scope(node.range)
        {
            selected.get_mut(owner).footnotes.insert(node.range);
        }
    }
    Ok(Scopes {
        body: selected.body.with_footnotes(analysis)?,
        notes: selected.notes.with_footnotes(analysis)?,
    })
}

impl Selection {
    fn with_footnotes(self, analysis: &Analysis) -> HostResult<SelectedContent> {
        let Self {
            mut equations,
            mut citations,
            footnotes,
        } = self;
        let mut stem_ranges = BTreeSet::new();
        let mut footnote_equations = BTreeSet::new();
        let mut definitions = BTreeSet::new();
        for &range in &footnotes {
            let (footnote, _) = analysis
                .document()
                .catalogs()
                .footnote_occurrence(range)
                .ok_or_else(|| {
                    HostError::protocol("unknown footnote reference range").at(Some(range))
                })?;
            if !footnotes.contains(&footnote.definition_range) {
                return Err(HostError::new(
                    "slides-footnote-outside-scope",
                    "footnote definition is outside the allowed slide scope",
                )
                .at(Some(range)));
            }
            if !definitions.insert(footnote.definition_range) {
                continue;
            }
            let inlines = analysis
                .document()
                .footnote_body(footnote.definition_range)
                .ok_or_else(|| HostError::protocol("footnote body is missing").at(Some(range)))?;
            let mut unsupported_anchor = None;
            walk_inlines(inlines, |node| match node {
                SemanticNode::Inline(Inline::Macro(node))
                    if matches!(
                        node.kind,
                        StandardMacroKind::Anchor | StandardMacroKind::BibliographyAnchor
                    ) =>
                {
                    unsupported_anchor.get_or_insert(node.range);
                }
                SemanticNode::Inline(Inline::Formula(formula)) => {
                    footnote_equations.insert(formula.range);
                    if formula.uses_stem_attribute {
                        stem_ranges.insert(formula.range);
                    }
                    equations.push((
                        range,
                        FormulaProjection {
                            kind: FormulaKind::Inline,
                            language: formula.language,
                            source_range: formula.range,
                            content_range: formula.content_range,
                            source: formula.value.clone(),
                        },
                    ));
                }
                SemanticNode::Inline(Inline::Macro(node))
                    if node.kind == StandardMacroKind::Citation =>
                {
                    citations.push((
                        range,
                        Citation {
                            range: node.range,
                            order: 0,
                            keys: node
                                .attributes
                                .iter()
                                .filter(|a| a.name.is_none())
                                .map(|a| CitationKey {
                                    range: a.value_range,
                                    value: a.value.clone(),
                                })
                                .collect(),
                            attributes: node
                                .attributes
                                .iter()
                                .filter(|a| a.name.is_some())
                                .cloned()
                                .collect(),
                        },
                    ));
                }
                _ => {}
            });
            if let Some(range) = unsupported_anchor {
                return Err(HostError::new(
                    "slides-footnote-anchor-unsupported",
                    "anchor and bibliography definitions inside slide footnotes are unsupported",
                )
                .at(Some(range)));
            }
        }
        equations.sort_unstable_by_key(|(order, formula)| (*order, formula.source_range));
        citations.sort_unstable_by_key(|(order, citation)| (*order, citation.range));
        Ok(SelectedContent {
            equations: equations.into_iter().map(|(_, value)| value).collect(),
            citations: citations
                .into_iter()
                .enumerate()
                .map(|(order, (_, mut value))| {
                    value.order = order as u32;
                    value
                })
                .collect(),
            stem_ranges,
            footnote_equations,
        })
    }
}
