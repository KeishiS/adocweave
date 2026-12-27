use std::collections::BTreeMap;
use std::fmt::Write as _;

use adocweave_core::output::diagnostics::Diagnostic;
use adocweave_core::output::html::{HtmlOutput, RenderPolicy};
use adocweave_core::preprocess::{ExpandedRange, OriginRange, PreprocessedAnalysis, SourceOrigin};
use adocweave_core::text::TextSize;

use crate::check_output::{DiagnosticCounts, ProjectSourceView, SourceLocations};
use crate::cli_error::{CliError, html_policy_error};

use super::html_policy;

#[derive(Default)]
pub(crate) struct DiagnosticReport {
    pub(crate) output: String,
    pub(crate) counts: DiagnosticCounts,
}

pub(crate) fn render_analysis(
    analysis: &adocweave_core::Analysis,
    render_policy: &RenderPolicy,
) -> Result<HtmlOutput, CliError> {
    html_policy::render_checked(analysis.document(), render_policy).map_err(html_policy_error)
}

pub(crate) fn render_diagnostics(
    analysis: &PreprocessedAnalysis,
    diagnostics: &[Diagnostic],
    sources: &BTreeMap<adocweave_core::SourceId, ProjectSourceView<'_>>,
) -> Result<DiagnosticReport, CliError> {
    let mut locations = SourceLocations::new(analysis, sources);
    let mut report = DiagnosticReport::default();
    for diagnostic in diagnostics {
        report.push(&mut locations, diagnostic, None)?;
    }
    Ok(report)
}

impl DiagnosticReport {
    /// Project a renderer's expanded range once; project checks already have origins.
    pub(crate) fn push(
        &mut self,
        locations: &mut SourceLocations<'_>,
        diagnostic: &Diagnostic,
        projected: Option<&[SourceOrigin]>,
    ) -> Result<(), CliError> {
        let mut mapped;
        let origins = if let Some(origins) = projected {
            origins
        } else {
            let input = locations.analysis;
            mapped = input
                .document
                .origins_for_range(ExpandedRange::new(diagnostic.range));
            // An empty input has no source-map segments.
            if mapped.is_empty()
                && input.document.source.is_empty()
                && diagnostic.range.is_empty()
                && diagnostic.range.start() == TextSize::ZERO
            {
                mapped.push(SourceOrigin {
                    source_id: input.analysis.source_id().cloned(),
                    range: OriginRange::new(diagnostic.range),
                });
            }
            &mapped
        };
        if origins.is_empty() {
            return Err(CliError::Serialize(
                "render diagnostic has no original source range".to_owned(),
            ));
        }
        for origin in origins {
            let (name, position) = locations.locate(origin)?;
            self.counts.add(diagnostic.severity);
            writeln!(
                self.output,
                "{}:{}:{}: {}[{}]: {}",
                name,
                position.line + 1,
                position.character + 1,
                diagnostic.severity.as_str(),
                diagnostic.code.as_str(),
                diagnostic.message
            )
            .expect("writing to a String cannot fail");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use adocweave_core::output::diagnostics::Severity;
    use adocweave_core::preprocess::{
        EffectiveProcessingOptions, PreprocessInputs, PreprocessOptions, ResourceSnapshot,
    };
    use adocweave_core::resolution::{
        GeneratedBibliography, GeneratedBibliographyEntry, RenderInputs,
    };
    use adocweave_core::{AnalysisOptions, SourceId};

    use crate::check_output::FailOn;

    use super::*;

    fn analyze(source: &str) -> PreprocessedAnalysis {
        EffectiveProcessingOptions::new(
            AnalysisOptions::default(),
            PreprocessOptions {
                source_id: Some(SourceId::new("document")),
                ..PreprocessOptions::default()
            },
        )
        .expect("options")
        .preprocess_and_analyze(
            source,
            &ResourceSnapshot::default(),
            PreprocessInputs::default(),
        )
        .expect("analysis")
    }

    fn sources(source: &str) -> BTreeMap<SourceId, ProjectSourceView<'_>> {
        BTreeMap::from([(
            SourceId::new("document"),
            ProjectSourceView {
                display_id: "document.adoc".to_owned(),
                source,
            },
        )])
    }

    #[test]
    fn conversion_retains_render_diagnostics_without_changing_safe_html() {
        let source = "link:javascript:alert(1)[unsafe]\n";
        let analysis = analyze(source);
        let output = render_analysis(&analysis.analysis, &RenderPolicy::default())
            .expect("rendered document");

        assert_eq!(output.html, "<p>unsafe</p>\n");
        assert_eq!(output.diagnostics.len(), 1);
        assert_eq!(output.diagnostics[0].code.as_str(), "invalid-url-scheme");
        let report = render_diagnostics(&analysis, &output.diagnostics, &sources(source))
            .expect("diagnostics");
        assert!(
            report
                .output
                .starts_with("document.adoc:1:6: warning[invalid-url-scheme]:")
        );
        assert!(!report.counts.fails(FailOn::Error));
    }

    #[test]
    fn only_error_render_diagnostics_reach_the_failure_threshold() {
        let source = "link:javascript:alert(1)[unsafe]\n";
        let analysis = analyze(source);
        let mut output = render_analysis(&analysis.analysis, &RenderPolicy::default())
            .expect("rendered document");

        for severity in [
            Severity::Error,
            Severity::Warning,
            Severity::Information,
            Severity::Hint,
        ] {
            output.diagnostics[0].severity = severity;
            let report = render_diagnostics(&analysis, &output.diagnostics, &sources(source))
                .expect("diagnostics");
            assert_eq!(
                report.counts.fails(FailOn::Error),
                severity == Severity::Error
            );
            assert!(report.output.contains(severity.as_str()));
        }
    }

    #[test]
    fn empty_document_render_errors_still_have_a_primary_source_location() {
        let analysis = analyze("");
        let inputs =
            RenderInputs::default().with_generated_bibliography(GeneratedBibliography::new(
                "References",
                vec![
                    GeneratedBibliographyEntry::new("one", "First.").with_number(1),
                    GeneratedBibliographyEntry::new("two", "Second.").with_number(1),
                ],
            ));
        let output = adocweave_core::output::html::render_with_inputs(
            analysis.analysis.document(),
            &RenderPolicy::default(),
            &inputs,
        );
        let report = render_diagnostics(&analysis, &output.diagnostics, &sources(""))
            .expect("diagnostics at an empty document start");

        assert!(report.counts.fails(FailOn::Error));
        assert!(
            report
                .output
                .contains("document.adoc:1:1: error[invalid-generated-bibliography-numbering]:")
        );
    }

    #[test]
    fn an_unmapped_render_range_is_rejected_instead_of_using_expanded_offsets() {
        let source = "link:javascript:alert(1)[unsafe]\n";
        let analysis = analyze(source);
        let mut output = render_analysis(&analysis.analysis, &RenderPolicy::default())
            .expect("rendered document");
        let outside = TextSize::new(source.len() + 1).expect("offset");
        output.diagnostics[0].range =
            adocweave_core::text::TextRange::new(outside, outside).expect("empty range");

        assert!(matches!(
            render_diagnostics(&analysis, &output.diagnostics, &sources(source)),
            Err(CliError::Serialize(message)) if message == "render diagnostic has no original source range"
        ));
    }
}
