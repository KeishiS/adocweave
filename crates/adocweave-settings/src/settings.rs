//! Sparse settings shared by files and programmatic requests.
use crate::{ConfigError, ConfigErrorCode, strict};
use adocweave_core::output::diagnostics::{
    LINT_RULES, RuleSettings as CoreRule, Severity as CoreSeverity, lint_rule,
};
use adocweave_core::output::html::{HtmlDocumentMode, RenderPolicy, is_role_name};
use adocweave_core::{AnalysisOptions, SyntaxMode as CoreSyntaxMode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "lowercase")]
pub enum SyntaxMode {
    #[default]
    Permissive,
    Strict,
}
crate::strict::string!(SyntaxMode);
crate::strict::serializable!(SyntaxMode);

impl From<SyntaxMode> for CoreSyntaxMode {
    fn from(value: SyntaxMode) -> Self {
        match value {
            SyntaxMode::Permissive => Self::Permissive,
            SyntaxMode::Strict => Self::Strict,
        }
    }
}

impl From<CoreSyntaxMode> for SyntaxMode {
    fn from(value: CoreSyntaxMode) -> Self {
        match value {
            CoreSyntaxMode::Permissive => Self::Permissive,
            CoreSyntaxMode::Strict => Self::Strict,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "lowercase")]
pub enum DocumentMode {
    #[default]
    Fragment,
    Complete,
}
crate::strict::string!(DocumentMode);
crate::strict::serializable!(DocumentMode);

impl From<DocumentMode> for HtmlDocumentMode {
    fn from(value: DocumentMode) -> Self {
        match value {
            DocumentMode::Fragment => Self::Fragment,
            DocumentMode::Complete => Self::Complete,
        }
    }
}

impl From<HtmlDocumentMode> for DocumentMode {
    fn from(value: HtmlDocumentMode) -> Self {
        match value {
            HtmlDocumentMode::Fragment => Self::Fragment,
            HtmlDocumentMode::Complete => Self::Complete,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Warning,
    Error,
    Information,
    Hint,
}
crate::strict::string!(Severity);
crate::strict::serializable!(Severity);

impl From<Severity> for CoreSeverity {
    fn from(value: Severity) -> Self {
        match value {
            Severity::Warning => Self::Warning,
            Severity::Error => Self::Error,
            Severity::Information => Self::Information,
            Severity::Hint => Self::Hint,
        }
    }
}

impl From<CoreSeverity> for Severity {
    fn from(value: CoreSeverity) -> Self {
        match value {
            CoreSeverity::Warning => Self::Warning,
            CoreSeverity::Error => Self::Error,
            CoreSeverity::Information => Self::Information,
            CoreSeverity::Hint => Self::Hint,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(export_to = "protocol.d.mts", optional_fields)
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub syntax_mode: Option<SyntaxMode>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub lint: Option<LintSettings>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub html: Option<HtmlSettings>,
}
strict::object!(Settings);
strict::serializable!(Settings);

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(export_to = "protocol.d.mts", optional_fields)
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct LintSettings {
    #[serde(
        default,
        deserialize_with = "strict::entries",
        skip_serializing_if = "Option::is_none"
    )]
    pub rules: Option<BTreeMap<String, RuleSettings>>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_line_length: Option<u32>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_consecutive_blank_lines: Option<u32>,
}
strict::object!(LintSettings);
strict::serializable!(LintSettings);

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(export_to = "protocol.d.mts", optional_fields)
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleSettings {
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub enabled: Option<bool>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub severity: Option<Severity>,
}
strict::object!(RuleSettings);
strict::serializable!(RuleSettings);

#[derive(Clone, Debug, Default, Deserialize, Serialize, Eq, PartialEq)]
#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(export_to = "protocol.d.mts", optional_fields)
)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct HtmlSettings {
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub document_mode: Option<DocumentMode>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub roles: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub bibliography_labels: Option<bool>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub render_ui_macros: Option<bool>,
    #[serde(
        default,
        deserialize_with = "strict::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub preserve_cjk_macro_space: Option<bool>,
}
strict::object!(HtmlSettings);
strict::serializable!(HtmlSettings);

impl RuleSettings {
    pub fn apply(&self, current: &mut CoreRule) {
        if let Some(value) = self.enabled {
            current.enabled = value;
        }
        if let Some(value) = self.severity {
            current.severity = value.into();
        }
    }
}

impl Settings {
    /// Validate independently of any subsequent overrides. A valid override
    /// cannot hide an invalid file or a malformed programmatic request.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if let Some(lint) = &self.lint {
            for (name, value) in [
                ("maxLineLength", lint.max_line_length),
                ("maxConsecutiveBlankLines", lint.max_consecutive_blank_lines),
            ] {
                if value == Some(0) {
                    return Err(ConfigError::new(
                        ConfigErrorCode::InvalidLimit,
                        "limit must be positive",
                    )
                    .at(format!("settings.lint.{name}")));
                }
            }
            if let Some(rules) = &lint.rules {
                for name in rules.keys() {
                    if lint_rule(name).is_none() {
                        return Err(ConfigError::new(
                            ConfigErrorCode::InvalidRule,
                            "unknown lint rule",
                        )
                        .at(format!("settings.lint.rules.{name}")));
                    }
                }
            }
        }
        if let Some(roles) = self.html.as_ref().and_then(|html| html.roles.as_ref())
            && let Some(index) = roles.iter().position(|role| !is_role_name(role))
        {
            return Err(ConfigError::new(
                ConfigErrorCode::InvalidRole,
                "role names must use ASCII letters, digits, '-' and '_'",
            )
            .at(format!("settings.html.roles[{index}]")));
        }
        Ok(())
    }

    /// Apply one layer to the current values. No output is requested by this operation.
    pub fn apply(
        &self,
        analysis: &mut AnalysisOptions,
        html: &mut RenderPolicy,
    ) -> Result<(), ConfigError> {
        self.validate()?;
        if let Some(mode) = self.syntax_mode {
            analysis.syntax.syntax_mode = mode.into();
        }
        if let Some(options) = &self.lint {
            let lint = &mut analysis.diagnostics.lint;
            if let Some(length) = options.max_line_length {
                lint.max_line_length = length as usize;
            }
            if let Some(count) = options.max_consecutive_blank_lines {
                lint.max_consecutive_blank_lines = count as usize;
            }
            if let Some(rules) = &options.rules {
                for (name, rule) in rules {
                    let id = lint_rule(name).expect("validated rule").id;
                    let mut current = lint.rule(id);
                    rule.apply(&mut current);
                    lint.set_rule(id, current);
                }
            }
        }
        if let Some(options) = &self.html {
            if let Some(mode) = options.document_mode {
                html.document_mode = mode.into();
            }
            if let Some(roles) = &options.roles {
                html.roles.allowed = roles.iter().cloned().collect();
            }
            if let Some(value) = options.bibliography_labels {
                html.bibliography_labels = value;
            }
            if let Some(value) = options.render_ui_macros {
                html.render_ui_macros = value;
            }
            if let Some(value) = options.preserve_cjk_macro_space {
                html.preserve_cjk_macro_space = value;
            }
        }
        Ok(())
    }

    /// Snapshot the effective portable values for display, excluding host data.
    pub fn effective(analysis: &AnalysisOptions, html: &RenderPolicy) -> Self {
        let lint = &analysis.diagnostics.lint;
        let rules = LINT_RULES
            .iter()
            .map(|descriptor| {
                let value = lint.rule(descriptor.id);
                (
                    descriptor.id.as_str().to_owned(),
                    RuleSettings {
                        enabled: Some(value.enabled),
                        severity: Some(value.severity.into()),
                    },
                )
            })
            .collect();
        Self {
            syntax_mode: Some(analysis.syntax.syntax_mode.into()),
            lint: Some(LintSettings {
                rules: Some(rules),
                max_line_length: Some(lint.max_line_length as u32),
                max_consecutive_blank_lines: Some(lint.max_consecutive_blank_lines as u32),
            }),
            html: Some(HtmlSettings {
                document_mode: Some(html.document_mode.into()),
                roles: Some(html.roles.allowed.iter().cloned().collect()),
                bibliography_labels: Some(html.bibliography_labels),
                render_ui_macros: Some(html.render_ui_macros),
                preserve_cjk_macro_space: Some(html.preserve_cjk_macro_space),
            }),
        }
    }
}
