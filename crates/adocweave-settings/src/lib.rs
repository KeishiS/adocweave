//! Shared settings decoded without filesystem or network access.
//! A caller supplies the document, chooses the overrides and controls any I/O.
mod error;
pub mod project;
mod settings;
mod strict;

use serde::{Deserialize, Serialize};

pub use error::{ConfigError, ConfigErrorCode};
pub use project::ProjectOptions;
pub use settings::{
    DocumentMode, HtmlSettings, LintSettings, RuleSettings, Settings, Severity, SyntaxMode,
};

pub const FILE_NAME: &str = ".adocweave.json";
pub const SCHEMA_VERSION: u32 = 3;
pub const MAX_CONFIG_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(remote = "Self", rename_all = "camelCase", deny_unknown_fields)]
pub struct ConfigFile {
    pub schema_version: u32,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub project: ProjectOptions,
}
strict::object!(ConfigFile);

/// Data safe to reuse across documents or workers. Native settings are never copied.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-rs", derive(ts_rs::TS), ts(export_to = "protocol.d.mts"))]
#[serde(rename_all = "camelCase")]
pub struct ParsedConfig {
    pub settings: Settings,
    pub project_only: Vec<String>,
}

impl ConfigFile {
    pub fn portable(self) -> ParsedConfig {
        ParsedConfig {
            settings: self.settings,
            project_only: self.project.supplied(),
        }
    }
}

/// Decode and validate a single versioned configuration. No paths are resolved.
pub fn parse(text: &str) -> Result<ConfigFile, ConfigError> {
    if text.len() > MAX_CONFIG_BYTES {
        return Err(ConfigError::new(
            ConfigErrorCode::InvalidLimit,
            "configuration exceeds 1 MiB",
        ));
    }
    let mut input = serde_json::Deserializer::from_str(text);
    let config: ConfigFile = serde_path_to_error::deserialize(&mut input)
        .map_err(|error| ConfigError::json(error.inner(), &error.path().to_string()))?;
    input.end().map_err(|error| ConfigError::json(&error, ""))?;
    if config.schema_version != SCHEMA_VERSION {
        return Err(ConfigError::new(
            ConfigErrorCode::UnsupportedSchema,
            "only schema version 3 is supported",
        )
        .at("schemaVersion"));
    }
    config.settings.validate()?;
    config.project.validate()?;
    Ok(config)
}
