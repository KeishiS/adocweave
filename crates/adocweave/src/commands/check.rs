use std::collections::BTreeMap;
use std::fmt::Write as _;

use adocweave_core::output::diagnostics as diagnostic;
use adocweave_core::preprocess::{ProjectedDiagnostic, SourceOrigin};
use adocweave_project::ProjectExpandedAnalysis;

use crate::check_output::{
    DiagnosticCounts, DiagnosticFormat, FailOn, ProjectSourceView, SourceLocations,
    github_annotation, sarif_log, sarif_result,
};
use crate::cli_error::CliError;
use crate::diagnostic_json;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Options {
    pub(crate) slides: bool,
    pub(crate) check_xref_anchors: bool,
    pub(crate) format: DiagnosticFormat,
    pub(crate) fail_on: FailOn,
    pub(crate) summary: bool,
    pub(crate) fix: bool,
    pub(crate) diff: bool,
    pub(crate) enabled_rules: Vec<diagnostic::LintRuleId>,
}

/// One report spans the entire command, even when several inputs include
/// the same source. Machine formats get their envelope only at the end.
pub(crate) struct Report {
    pub(crate) counts: DiagnosticCounts,
    output: Output,
}

enum Output {
    Human(String),
    Github(String),
    Json(Vec<serde_json::Value>),
    Sarif(Vec<serde_json::Value>),
}

struct Finding<'a> {
    projected: &'a ProjectedDiagnostic,
    origin: &'a SourceOrigin,
    source: &'a str,
    target: Option<&'a str>,
}

impl Report {
    pub(crate) fn new(format: DiagnosticFormat) -> Self {
        Self {
            counts: DiagnosticCounts::default(),
            output: match format {
                DiagnosticFormat::Human => Output::Human(String::new()),
                DiagnosticFormat::Github => Output::Github(String::new()),
                DiagnosticFormat::Json => Output::Json(Vec::new()),
                DiagnosticFormat::Sarif => Output::Sarif(Vec::new()),
            },
        }
    }

    pub(crate) fn push_diff(&mut self, diff: &str) {
        let Output::Human(output) = &mut self.output else {
            unreachable!("--diff requires --format human");
        };
        output.push_str(diff);
    }

    pub(crate) fn add_document(
        &mut self,
        analysis: &ProjectExpandedAnalysis,
        sources: &BTreeMap<adocweave_core::SourceId, ProjectSourceView<'_>>,
    ) -> Result<(), CliError> {
        let mut locations = SourceLocations::new(&analysis.preprocessed, sources);
        let mut files = Vec::new();
        for (projected, target) in analysis.diagnostics() {
            for origin in &projected.origins {
                let (_, view) = locations.source(origin)?;
                let finding = Finding {
                    projected,
                    origin,
                    source: &view.display_id,
                    target,
                };
                if target.is_some() {
                    files.push(finding);
                } else {
                    self.push(finding, &mut locations)?;
                }
            }
        }
        // Keep file diagnostics last, ordered by the displayed source name.
        files.sort_by_key(|item| {
            (
                item.source,
                item.origin.range.text_range(),
                item.projected.diagnostic.code.as_str(),
                item.target,
            )
        });
        for finding in files {
            self.push(finding, &mut locations)?;
        }
        Ok(())
    }

    fn push(
        &mut self,
        finding: Finding<'_>,
        locations: &mut SourceLocations<'_>,
    ) -> Result<(), CliError> {
        let Finding {
            projected,
            origin,
            source,
            target,
        } = finding;
        let diagnostic = &projected.diagnostic;
        self.counts.add(diagnostic.severity);
        let code = diagnostic.code.as_str();
        let message = &diagnostic.message;
        let local_id = || {
            format!(
                "{code}@{source}:{}:{}",
                origin.range.start().to_u32(),
                origin.range.end().to_u32()
            )
        };
        let position = |locations: &mut SourceLocations<'_>| {
            let (_, at) = locations.locate(origin)?;
            Ok::<_, CliError>((at.line + 1, at.character + 1))
        };
        match &mut self.output {
            Output::Json(records) => {
                let mut record =
                    diagnostic_json::projected_record(projected, origin, source, locations)?;
                // Only local targets need a line index in addition to a byte range.
                if let Some(path) = target {
                    let (line, column) = position(locations)?;
                    record["id"] = local_id().into();
                    record["target"] = path.into();
                    record["line"] = line.into();
                    record["column"] = column.into();
                }
                records.push(record);
            }
            Output::Human(output) => {
                let (line, column) = position(locations)?;
                write!(
                    output,
                    "{}:{line}:{column}: {}[{code}]: {message}",
                    visible(source),
                    diagnostic.severity.as_str()
                )
                .unwrap();
                if let Some(path) = target {
                    write!(output, " (target: {})", visible(path)).unwrap();
                }
                output.push('\n');
            }
            Output::Github(output) => {
                let (line, column) = position(locations)?;
                output.push_str(&github_annotation(
                    diagnostic.severity,
                    code,
                    message,
                    source,
                    line,
                    column,
                ));
            }
            Output::Sarif(records) => {
                let (line, column) = position(locations)?;
                let id = if source == "<stdin>" && target.is_none() {
                    diagnostic.id.as_str().to_owned()
                } else {
                    local_id()
                };
                records.push(sarif_result(
                    &id,
                    diagnostic.severity,
                    code,
                    message,
                    source,
                    line,
                    column,
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn finish(self) -> String {
        match self.output {
            Output::Human(text) | Output::Github(text) => text,
            Output::Json(records) => {
                serde_json::to_string(&records).expect("JSON records are serializable")
            }
            Output::Sarif(records) => sarif_log(records),
        }
    }
}

fn visible(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.contains(char::is_control) {
        return value.into();
    }
    let mut output = String::new();
    for character in value.chars() {
        if character.is_control() {
            output.extend(character.escape_default());
        } else {
            output.push(character);
        }
    }
    output.into()
}
