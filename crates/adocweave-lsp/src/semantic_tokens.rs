//! Pure Semantic Tokens projection over an adopted analysis snapshot.

use adocweave_core::Analysis;
use adocweave_core::semantic::{Inline, ReferenceTargetKind};
use adocweave_core::text::{SourceDocument, TextRange};
use async_lsp::lsp_types as lsp;

use crate::cancellation::{QueryCancellation, QueryResult};
use crate::position::{PositionEncoding, range_to_lsp};

pub(crate) fn tokens(
    analysis: &Analysis,
    encoding: PositionEncoding,
    cancellation: &QueryCancellation,
) -> QueryResult<lsp::SemanticTokens> {
    cancellation.check_now()?;
    let source_document = analysis.source_document();
    let mut raw = Vec::<(lsp::Position, u32, u32)>::new();
    for link in analysis.links() {
        cancellation.checkpoint()?;
        push_range(
            &mut raw,
            link.target_range,
            0,
            source_document,
            encoding,
            cancellation,
        )?;
    }
    for reference in analysis.references() {
        cancellation.checkpoint()?;
        push_range(
            &mut raw,
            reference.target_range,
            0,
            source_document,
            encoding,
            cancellation,
        )?;
    }
    for anchor in analysis
        .document()
        .anchors()
        .iter()
        .filter(|anchor| anchor.valid)
    {
        cancellation.checkpoint()?;
        push_range(
            &mut raw,
            anchor.id_range,
            1,
            source_document,
            encoding,
            cancellation,
        )?;
    }
    let mut inline_ranges = Vec::new();
    adocweave_core::semantic::walk(analysis.document(), |node| {
        let adocweave_core::semantic::SemanticNode::Inline(inline) = node else {
            return;
        };
        match inline {
            Inline::Literal { content_range, .. }
            | Inline::Passthrough { content_range, .. }
            | Inline::Formula(adocweave_core::semantic::InlineFormula { content_range, .. }) => {
                inline_ranges.push((*content_range, 0))
            }
            Inline::Text(_)
            | Inline::Styled { .. }
            | Inline::AttributeReference { .. }
            | Inline::Link(_)
            | Inline::HardBreak { .. }
            | Inline::Macro(_)
            | Inline::Reference(_) => {}
        }
    });
    for target in analysis
        .reference_targets()
        .iter()
        .filter(|target| target.kind == ReferenceTargetKind::InlineAnchor)
    {
        cancellation.checkpoint()?;
        push_range(
            &mut raw,
            target.id_range,
            1,
            source_document,
            encoding,
            cancellation,
        )?;
    }
    for (range, token_type) in inline_ranges {
        cancellation.checkpoint()?;
        push_range(
            &mut raw,
            range,
            token_type,
            source_document,
            encoding,
            cancellation,
        )?;
    }
    cancellation.check_now()?;
    raw.sort_by_key(|(position, length, token_type)| {
        (position.line, position.character, *length, *token_type)
    });
    raw.dedup();
    cancellation.check_now()?;

    let mut previous = lsp::Position::new(0, 0);
    let data = raw
        .into_iter()
        .map(|(position, length, token_type)| {
            let delta_line = position.line - previous.line;
            let delta_start = if delta_line == 0 {
                position.character - previous.character
            } else {
                position.character
            };
            previous = position;
            lsp::SemanticToken {
                delta_line,
                delta_start,
                length,
                token_type,
                token_modifiers_bitset: 0,
            }
        })
        .collect();
    Ok(lsp::SemanticTokens {
        result_id: None,
        data,
    })
}

pub(crate) fn response(
    analysis: Option<&Analysis>,
    encoding: PositionEncoding,
    cancellation: &QueryCancellation,
) -> QueryResult<lsp::SemanticTokensResult> {
    let tokens = match analysis {
        Some(analysis) => tokens(analysis, encoding, cancellation)?,
        None => lsp::SemanticTokens {
            result_id: None,
            data: Vec::new(),
        },
    };
    Ok(lsp::SemanticTokensResult::Tokens(tokens))
}

fn push_range(
    output: &mut Vec<(lsp::Position, u32, u32)>,
    range: TextRange,
    token_type: u32,
    source_document: &SourceDocument,
    encoding: PositionEncoding,
    cancellation: &QueryCancellation,
) -> QueryResult<()> {
    let range = range_to_lsp(range, source_document, encoding)?;
    for line in range.start.line..=range.end.line {
        cancellation.checkpoint()?;
        let start = if line == range.start.line {
            range.start.character
        } else {
            0
        };
        let end = if line == range.end.line {
            range.end.character
        } else {
            source_document
                .line_length(line, encoding.core())
                .map_err(|error| error.to_string())?
        };
        if end > start {
            output.push((lsp::Position::new(line, start), end - start, token_type));
        }
    }
    Ok(())
}
