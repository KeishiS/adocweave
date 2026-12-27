//! Settings consumed by native projects. Validation here does not open or resolve paths.

use std::collections::{BTreeMap, BTreeSet};

use adocweave_core::output::terminal::TerminalRole;
use serde::{Deserialize, Serialize};

use crate::{ConfigError, ConfigErrorCode};

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct ProjectOptions {
    #[serde(default, deserialize_with = "crate::strict::entries")]
    pub attributes: Option<BTreeMap<String, Attribute>>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub resources: Option<Resources>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub local_targets: Option<LocalTargets>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub max_lint_diagnostics: Option<u32>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub format: Option<Format>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub terminal: Option<Terminal>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub stylesheet_files: Option<Vec<String>>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub stylesheet_urls: Option<Vec<String>>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub math: Option<Math>,
}
crate::strict::object!(ProjectOptions);

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct Attribute {
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub value: Option<String>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub unset: Option<bool>,
}
crate::strict::object!(Attribute);

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct Resources {
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub include: Option<bool>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub roots: Option<Vec<String>>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub max_files: Option<usize>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub max_total_bytes: Option<u64>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub max_resource_bytes: Option<u64>,
}
crate::strict::object!(Resources);

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct LocalTargets {
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub project_root: Option<String>,
}
crate::strict::object!(LocalTargets);

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct Format {
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub newline: Option<Newline>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub final_newline: Option<bool>,
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub max_consecutive_blank_lines: Option<u32>,
}
crate::strict::object!(Format);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "lowercase")]
pub enum Newline {
    Lf,
    CrLf,
}
crate::strict::string!(Newline);

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct Terminal {
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub theme: Option<TerminalTheme>,
    #[serde(default, deserialize_with = "crate::strict::entries")]
    pub colors: Option<BTreeMap<String, TerminalColor>>,
}
crate::strict::object!(Terminal);

/// A palette written for the background a terminal is read on.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "kebab-case")]
pub enum TerminalTheme {
    Dark,
    Light,
}
crate::strict::string!(TerminalTheme);
crate::strict::serializable!(TerminalTheme);

/// One of the colors every terminal has, or the one it was already using.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "kebab-case")]
pub enum TerminalColor {
    Default,
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
}
crate::strict::string!(TerminalColor);
crate::strict::serializable!(TerminalColor);

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct Math {
    #[serde(default, deserialize_with = "crate::strict::present")]
    pub extensions: Option<Vec<MathExtension>>,
}
crate::strict::object!(Math);

/// Optional bundled TeX extensions, in deterministic loading order.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "lowercase")]
#[cfg_attr(
    feature = "ts-rs",
    derive(ts_rs::TS),
    ts(rename = "Extension", export_to = "protocol.d.mts")
)]
pub enum MathExtension {
    /// Colored mathematical expressions.
    Color,
    /// Cancellation marks.
    Cancel,
    /// Additional AMS-compatible mathematical notation.
    Mathtools,
}
crate::strict::string!(MathExtension);
crate::strict::serializable!(MathExtension);

impl MathExtension {
    /// Returns the configuration and helper-protocol name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Color => "color",
            Self::Cancel => "cancel",
            Self::Mathtools => "mathtools",
        }
    }
}

/// Effective retained-resource ceilings from project configuration.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ProjectResourceLimits {
    pub max_files: usize,
    pub max_total_bytes: u64,
    pub max_resource_bytes: u64,
}

impl Default for ProjectResourceLimits {
    fn default() -> Self {
        Self {
            max_files: 10_000,
            max_total_bytes: 50 * 1024 * 1024,
            max_resource_bytes: 10 * 1024 * 1024,
        }
    }
}

impl ProjectOptions {
    /// Report only group names, never attribute names, URLs or paths.
    pub(crate) fn supplied(&self) -> Vec<String> {
        [
            ("attributes", self.attributes.is_some()),
            ("format", self.format.is_some()),
            ("localTargets", self.local_targets.is_some()),
            ("math", self.math.is_some()),
            ("maxLintDiagnostics", self.max_lint_diagnostics.is_some()),
            ("resources", self.resources.is_some()),
            ("stylesheetFiles", self.stylesheet_files.is_some()),
            ("stylesheetUrls", self.stylesheet_urls.is_some()),
            ("terminal", self.terminal.is_some()),
        ]
        .into_iter()
        .filter(|(_, supplied)| *supplied)
        .map(|(name, _)| format!("project.{name}"))
        .collect()
    }

    pub(crate) fn validate(&self) -> Result<(), ConfigError> {
        if let Some(attributes) = &self.attributes {
            for (name, attribute) in attributes {
                if !matches!(
                    (&attribute.value, attribute.unset),
                    (Some(_), None) | (None, Some(true))
                ) {
                    return Err(ConfigError::new(
                        ConfigErrorCode::InvalidAttribute,
                        "set exactly one of value or unset=true",
                    )
                    .at(format!("project.attributes.{name}")));
                }
            }
        }
        if let Some(resources) = &self.resources {
            resources.validate()?;
        }
        if let Some(targets) = &self.local_targets {
            if let Some(root) = &targets.project_root {
                validate_path(root, "project.localTargets.projectRoot")?;
            } else if targets.enabled == Some(true) {
                return Err(ConfigError::new(
                    ConfigErrorCode::InvalidPath,
                    "enabled local target checks require projectRoot",
                )
                .at("project.localTargets.projectRoot"));
            }
        }
        if self.max_lint_diagnostics == Some(0) {
            return Err(
                ConfigError::new(ConfigErrorCode::InvalidLimit, "limit must be positive")
                    .at("project.maxLintDiagnostics"),
            );
        }
        if self
            .format
            .as_ref()
            .is_some_and(|format| format.max_consecutive_blank_lines == Some(0))
        {
            return Err(
                ConfigError::new(ConfigErrorCode::InvalidLimit, "limit must be positive")
                    .at("project.format.maxConsecutiveBlankLines"),
            );
        }
        if let Some(colors) = self
            .terminal
            .as_ref()
            .and_then(|terminal| terminal.colors.as_ref())
        {
            for name in colors.keys() {
                if !TerminalRole::is_name(name) {
                    return Err(ConfigError::new(
                        ConfigErrorCode::InvalidTerminalRole,
                        "unknown terminal role",
                    )
                    .at(format!("project.terminal.colors.{name}")));
                }
            }
        }
        for (index, path) in self.stylesheet_files.iter().flatten().enumerate() {
            validate_path(path, format!("project.stylesheetFiles[{index}]"))?;
        }
        if let Some(extensions) = self.math.as_ref().and_then(|math| math.extensions.as_ref()) {
            let mut seen = BTreeSet::new();
            for (index, extension) in extensions.iter().enumerate() {
                if !seen.insert(extension) {
                    return Err(ConfigError::new(
                        ConfigErrorCode::InvalidMathExtension,
                        "duplicate math extension",
                    )
                    .at(format!("project.math.extensions[{index}]")));
                }
            }
        }
        Ok(())
    }
}

impl Resources {
    pub fn limits(&self) -> ProjectResourceLimits {
        let defaults = ProjectResourceLimits::default();
        ProjectResourceLimits {
            max_files: self.max_files.unwrap_or(defaults.max_files),
            max_total_bytes: self.max_total_bytes.unwrap_or(defaults.max_total_bytes),
            max_resource_bytes: self
                .max_resource_bytes
                .unwrap_or(defaults.max_resource_bytes),
        }
    }

    fn validate(&self) -> Result<(), ConfigError> {
        let limits = self.limits();
        let ceiling = ProjectResourceLimits::default();
        for (field, value, maximum) in [
            (
                "maxFiles",
                limits.max_files as u64,
                ceiling.max_files as u64,
            ),
            (
                "maxTotalBytes",
                limits.max_total_bytes,
                ceiling.max_total_bytes,
            ),
            (
                "maxResourceBytes",
                limits.max_resource_bytes,
                ceiling.max_resource_bytes,
            ),
        ] {
            if value == 0 || value > maximum {
                return Err(ConfigError::new(
                    ConfigErrorCode::InvalidLimit,
                    "limit must be positive and cannot exceed the host ceiling",
                )
                .at(format!("project.resources.{field}")));
            }
        }
        if limits.max_resource_bytes > limits.max_total_bytes {
            return Err(ConfigError::new(
                ConfigErrorCode::InvalidLimit,
                "resource limit exceeds the total byte limit",
            )
            .at("project.resources.maxResourceBytes"));
        }
        for (index, path) in self.roots.iter().flatten().enumerate() {
            validate_path(path, format!("project.resources.roots[{index}]"))?;
        }
        Ok(())
    }
}

fn validate_path(path: &str, field: impl Into<String>) -> Result<(), ConfigError> {
    let drive = path.as_bytes().get(1) == Some(&b':') && path.as_bytes()[0].is_ascii_alphabetic();
    if path.is_empty()
        || path.starts_with('/')
        || drive
        || path.contains(['\\', '\0'])
        || path.split('/').any(|part| part == "..")
    {
        return Err(ConfigError::new(
            ConfigErrorCode::InvalidPath,
            "path must stay inside the project directory and use `/` separators",
        )
        .at(field));
    }
    Ok(())
}
