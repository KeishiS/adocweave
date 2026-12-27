//! Stable diagnostic output and CI failure contracts.

use crate::cli_error::CliError;
use adocweave_core::SourceId;
use adocweave_core::output::diagnostics as diagnostic;
use adocweave_core::preprocess::{PreprocessedAnalysis, SourceOrigin};
use adocweave_core::text::{Position, PositionEncoding, SourceDocument};
use std::collections::{BTreeMap, btree_map::Entry};

pub(crate) struct ProjectSourceView<'source> {
    pub(crate) display_id: String,
    pub(crate) source: &'source str,
}

/// Build at most one position index per original file, on first use.
pub(crate) struct SourceLocations<'a> {
    pub(crate) analysis: &'a PreprocessedAnalysis,
    sources: &'a BTreeMap<SourceId, ProjectSourceView<'a>>,
    indexes: BTreeMap<&'a SourceId, SourceDocument>,
}

impl<'a> SourceLocations<'a> {
    pub(crate) fn new(
        analysis: &'a PreprocessedAnalysis,
        sources: &'a BTreeMap<SourceId, ProjectSourceView<'a>>,
    ) -> Self {
        Self {
            analysis,
            sources,
            indexes: BTreeMap::new(),
        }
    }

    pub(crate) fn source(
        &self,
        origin: &SourceOrigin,
    ) -> Result<(&'a SourceId, &'a ProjectSourceView<'a>), CliError> {
        let source = origin
            .source_id
            .as_ref()
            .or_else(|| self.analysis.analysis.source_id());
        source
            .and_then(|id| self.sources.get_key_value(id))
            .ok_or_else(|| {
                CliError::Serialize(format!(
                    "project result has no source body for {}",
                    source.map_or("<unknown>", SourceId::as_str)
                ))
            })
    }

    pub(crate) fn locate(
        &mut self,
        origin: &SourceOrigin,
    ) -> Result<(&'a str, Position), CliError> {
        let (id, view) = self.source(origin)?;
        let index = match self.indexes.entry(id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                entry.insert(SourceDocument::new(view.source).map_err(CliError::Position)?)
            }
        };
        let at = index
            .offset_to_position(origin.range.start(), PositionEncoding::Utf8)
            .map_err(CliError::Position)?;
        Ok((&view.display_id, at))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, clap::ValueEnum)]
pub(crate) enum DiagnosticFormat {
    #[default]
    Human,
    Json,
    Github,
    Sarif,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, clap::ValueEnum)]
pub(crate) enum FailOn {
    #[default]
    Error,
    Warning,
    Never,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct DiagnosticCounts {
    errors: usize,
    warnings: usize,
    information: usize,
    hints: usize,
}

impl DiagnosticCounts {
    pub(crate) fn add(&mut self, severity: diagnostic::Severity) {
        match severity {
            diagnostic::Severity::Error => self.errors += 1,
            diagnostic::Severity::Warning => self.warnings += 1,
            diagnostic::Severity::Information => self.information += 1,
            diagnostic::Severity::Hint => self.hints += 1,
        }
    }

    pub(crate) const fn fails(self, threshold: FailOn) -> bool {
        match threshold {
            FailOn::Error => self.errors > 0,
            FailOn::Warning => self.errors > 0 || self.warnings > 0,
            FailOn::Never => false,
        }
    }

    pub(crate) fn summary(self) -> String {
        format!(
            "errors={}, warnings={}, information={}, hints={}",
            self.errors, self.warnings, self.information, self.hints
        )
    }
}

pub(crate) fn github_annotation(
    severity: diagnostic::Severity,
    code: &str,
    message: &str,
    source_id: &str,
    line: u32,
    column: u32,
) -> String {
    let command = match severity {
        diagnostic::Severity::Error => "error",
        diagnostic::Severity::Warning => "warning",
        diagnostic::Severity::Information | diagnostic::Severity::Hint => "notice",
    };
    format!(
        "::{command} file={},line={line},col={column},title={}::{}\n",
        github_property(source_id),
        github_property(code),
        github_message(message)
    )
}

fn github_message(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\r', "%0D")
        .replace('\n', "%0A")
}

fn github_property(value: &str) -> String {
    github_message(value)
        .replace(':', "%3A")
        .replace(',', "%2C")
}

pub(crate) fn sarif_result(
    diagnostic_id: &str,
    severity: diagnostic::Severity,
    code: &str,
    message: &str,
    source_id: &str,
    line: u32,
    column: u32,
) -> serde_json::Value {
    let level = match severity {
        diagnostic::Severity::Error => "error",
        diagnostic::Severity::Warning => "warning",
        diagnostic::Severity::Information | diagnostic::Severity::Hint => "note",
    };
    serde_json::json!({
        "ruleId": code,
        "level": level,
        "message": { "text": message },
        "partialFingerprints": {
            "adocweaveDiagnosticId": diagnostic_id,
        },
        "locations": [{
            "physicalLocation": {
                "artifactLocation": { "uri": source_id },
                "region": {
                    "startLine": line,
                    "startColumn": column,
                }
            }
        }]
    })
}

pub(crate) fn sarif_log(results: Vec<serde_json::Value>) -> String {
    serde_json::to_string(&serde_json::json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "AdocWeave",
                    "version": adocweave_core::VERSION,
                    "informationUri": "https://github.com/KeishiS/adocweave",
                }
            },
            "results": results,
        }]
    }))
    .expect("SARIF diagnostics are serializable")
}
