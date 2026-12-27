use std::path::Path;

use adocweave_core::output::formatter::{FormatConfig, FormatError, NewlineStyle, format_analysis};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Options {
    pub(crate) check: bool,
    pub(crate) write: bool,
    pub(crate) diff: bool,
    pub(crate) summary: bool,
}

impl Options {
    pub(crate) const fn batch_mode(self) -> bool {
        self.check || self.write || self.diff
    }
}

pub(crate) fn project_format_config(
    options: Options,
    input: &str,
    project: &adocweave_project::ProjectConfig,
) -> FormatConfig {
    let mut format = *project.format();
    if !options.batch_mode() {
        return format;
    }
    if !project.format_newline_explicit() {
        let bytes = input.as_bytes();
        let crlf = bytes.windows(2).filter(|window| *window == b"\r\n").count();
        let lf = bytes.iter().filter(|byte| **byte == b'\n').count();
        format.newline = if crlf > 0 && crlf.saturating_mul(2) >= lf {
            NewlineStyle::CrLf
        } else {
            NewlineStyle::Lf
        };
    }
    if !project.format_final_newline_explicit() {
        format.final_newline = input.ends_with('\n');
    }
    format
}

pub(crate) fn process_analysis(
    analysis: &adocweave_core::Analysis,
    format_config: &FormatConfig,
) -> Result<String, adocweave_core::text::PositionError> {
    match format_analysis(analysis, format_config, &adocweave_core::NeverCancel) {
        Ok(output) => Ok(output.formatted),
        Err(FormatError::Position(error)) => Err(error),
        Err(FormatError::Cancelled) => unreachable!("NeverCancel cannot cancel formatting"),
    }
}

pub(crate) struct BatchWorkflow {
    options: Options,
    pub(crate) changed: usize,
    pub(crate) output: String,
}

impl BatchWorkflow {
    pub(crate) fn new(options: Options) -> Self {
        Self {
            options,
            changed: 0,
            output: String::new(),
        }
    }

    /// Accumulate the diff and return only replacements that need writing.
    pub(crate) fn record(
        &mut self,
        path: &Path,
        original: &str,
        formatted: String,
    ) -> Option<String> {
        if original == formatted {
            return None;
        }
        self.changed += 1;
        if self.options.diff {
            self.output
                .push_str(&unified_diff(path, original, &formatted));
        }
        self.options.write.then_some(formatted)
    }

    pub(crate) fn formatting_required(&self) -> bool {
        self.options.check && self.changed > 0
    }
}

pub(crate) fn unified_diff(path: &Path, original: &str, formatted: &str) -> String {
    similar::TextDiff::from_lines(original, formatted)
        .unified_diff()
        .header(
            &format!("a/{}", path.display()),
            &format!("b/{}", path.display()),
        )
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{BatchWorkflow, Options};
    use std::path::Path;

    #[test]
    fn batch_collects_diff_and_write_decisions_without_touching_files() {
        let mut workflow = BatchWorkflow::new(Options {
            write: true,
            diff: true,
            ..Options::default()
        });
        let replacement = workflow.record(Path::new("a.adoc"), "本文  \n", "本文\n".into());
        assert_eq!(replacement.as_deref(), Some("本文\n"));
        assert_eq!(
            workflow.record(Path::new("b.adoc"), "b\n", "b\n".into()),
            None
        );
        assert_eq!(workflow.changed, 1);
        assert!(workflow.output.contains("--- a/a.adoc"));
        assert!(workflow.output.contains("+本文\n"));
        assert!(!workflow.output.contains("b.adoc"));
        assert!(!workflow.formatting_required());
    }

    #[test]
    fn check_failure_is_decided_after_the_complete_batch() {
        let mut workflow = BatchWorkflow::new(Options {
            check: true,
            ..Options::default()
        });
        assert_eq!(
            workflow.record(Path::new("manual.adoc"), "text  \n", "text\n".into()),
            None
        );
        assert!(workflow.formatting_required());
        assert!(workflow.output.is_empty());
    }
}
