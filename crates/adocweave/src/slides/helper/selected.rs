//! Audience-selected source content and footnotes confined to their own scope.

use super::{HostError, HostResult, Scope, protocol::Scopes};
use adocweave_core::{
    Analysis,
    semantic::{
        Block, Citation, CitationKey, Inline, InlineFormula, MathLanguage, SemanticNode,
        StandardMacroKind, walk, walk_inlines,
    },
    text::TextRange,
};
use std::collections::BTreeSet;

#[derive(Debug)]
pub struct SelectedContent<'a> {
    pub equations: Vec<SelectedEquation<'a>>,
    pub citations: Vec<Citation>,
}

#[derive(Debug)]
pub struct SelectedEquation<'a> {
    pub source_range: TextRange,
    pub language: MathLanguage,
    pub source: &'a str,
    pub display: bool,
    pub uses_stem_attribute: bool,
    pub footnote: Option<TextRange>,
}

impl<'a> SelectedEquation<'a> {
    fn inline(formula: &'a InlineFormula, footnote: Option<TextRange>) -> Self {
        Self {
            source_range: formula.range,
            language: formula.language,
            source: &formula.value,
            display: false,
            uses_stem_attribute: formula.uses_stem_attribute,
            footnote,
        }
    }
}

/// Keep placement separate from source location: a shared footnote is
/// displayed at its first occurrence, but diagnostics point to its definition.
#[derive(Default)]
struct Selection<'a> {
    equations: Vec<SelectedEquation<'a>>,
    citations: Vec<(TextRange, Citation)>,
    footnotes: BTreeSet<TextRange>,
}

/// Every item belongs to a single visible scope, or is omitted entirely.
pub fn selected_content(
    analysis: &Analysis,
    scope: impl Fn(TextRange) -> Option<Scope>,
) -> HostResult<Scopes<SelectedContent<'_>>> {
    let mut selected = Scopes {
        body: Selection::default(),
        notes: Selection::default(),
    };
    walk(analysis.document(), |node| {
        let equation = match node {
            SemanticNode::Inline(Inline::Formula(formula)) => {
                SelectedEquation::inline(formula, None)
            }
            SemanticNode::Block(Block::Math(block)) => SelectedEquation {
                source_range: block.range,
                language: block.language,
                source: &block.value,
                display: true,
                uses_stem_attribute: block
                    .metadata
                    .attributes
                    .iter()
                    .filter(|attribute| attribute.name.is_none())
                    .map(|attribute| attribute.value.as_str())
                    .eq(["stem"]),
                footnote: None,
            },
            _ => return,
        };
        if let Some(owner) = scope(equation.source_range) {
            selected.get_mut(owner).equations.push(equation);
        }
    });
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

impl<'a> Selection<'a> {
    fn with_footnotes(self, analysis: &'a Analysis) -> HostResult<SelectedContent<'a>> {
        let Self {
            mut equations,
            mut citations,
            footnotes,
        } = self;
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
                    equations.push(SelectedEquation::inline(formula, Some(range)));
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
        equations.sort_unstable_by_key(|formula| {
            (
                formula.footnote.unwrap_or(formula.source_range),
                formula.source_range,
            )
        });
        citations.sort_unstable_by_key(|(order, citation)| (*order, citation.range));
        Ok(SelectedContent {
            equations,
            citations: citations
                .into_iter()
                .enumerate()
                .map(|(order, (_, mut value))| {
                    value.order = order as u32;
                    value
                })
                .collect(),
        })
    }
}
