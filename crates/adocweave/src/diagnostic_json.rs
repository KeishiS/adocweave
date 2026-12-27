//! Convert projected positions and edits into CLI JSON records.
use adocweave_core::preprocess::{ProjectedDiagnostic, SourceOrigin};
use adocweave_core::text::TextRange;
use serde_json::{Value, json};

/// Serializes one origin of a diagnostic that came through include expansion.
///
/// A related range or edit can belong to a different input than the primary location.
pub(crate) fn projected_record(
    projected: &ProjectedDiagnostic,
    origin: &SourceOrigin,
    source_id: &str,
    locations: &crate::check_output::SourceLocations<'_>,
) -> Result<Value, crate::cli_error::CliError> {
    let mut related = Vec::new();
    for item in &projected.related {
        for location in &item.origins {
            let (_, view) = locations.source(location)?;
            related.push(json!({
                "sourceId": view.display_id,
                "range": range_value(location.range.text_range()),
                "message": item.value.message,
            }));
        }
    }
    let mut fixes = Vec::new();
    for fix in &projected.fixes {
        let mut edits = Vec::new();
        for edit in &fix.edits {
            for location in &edit.origins {
                let (_, view) = locations.source(location)?;
                edits.push(json!({
                    "sourceId": view.display_id,
                    "range": range_value(location.range.text_range()),
                    "replacement": edit.value.replacement,
                }));
            }
        }
        fixes.push(json!({
            "title": fix.title,
            "applicability": fix.applicability.as_str(),
            "applicable": fix.applicable,
            "edits": edits,
        }));
    }
    let diagnostic = &projected.diagnostic;
    Ok(json!({
        "id": diagnostic.id.as_str(),
        "code": diagnostic.code.as_str(),
        "severity": diagnostic.severity.as_str(),
        "sourceId": source_id,
        "range": range_value(origin.range.text_range()),
        "message": diagnostic.message,
        "related": related,
        "fixes": fixes,
    }))
}

fn range_value(range: TextRange) -> Value {
    json!({ "start": range.start().to_u32(), "end": range.end().to_u32() })
}
