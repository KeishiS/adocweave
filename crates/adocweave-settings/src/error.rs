use std::{error::Error, fmt};

/// Stable category for configuration failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConfigErrorCode {
    /// Configuration or search path could not be read safely.
    ReadFailed,
    /// JSON is malformed or contains an unknown field.
    InvalidJson,
    /// Schema version is not supported.
    UnsupportedSchema,
    /// Lint rule identifier is unknown.
    InvalidRule,
    /// External attribute has an ambiguous value.
    InvalidAttribute,
    /// Configured processing limit is invalid.
    InvalidLimit,
    /// Configured path is absolute or escapes its configuration directory.
    InvalidPath,
    /// Configured HTML role is not a class token.
    InvalidRole,
    /// Configured terminal color names a role that does not exist.
    InvalidTerminalRole,
    /// A math extension is unknown or repeated.
    InvalidMathExtension,
}

impl ConfigErrorCode {
    /// Returns the stable kebab-case code.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadFailed => "read-failed",
            Self::InvalidJson => "invalid-json",
            Self::UnsupportedSchema => "unsupported-schema",
            Self::InvalidRule => "invalid-rule",
            Self::InvalidAttribute => "invalid-attribute",
            Self::InvalidLimit => "invalid-limit",
            Self::InvalidPath => "invalid-path",
            Self::InvalidRole => "invalid-role",
            Self::InvalidTerminalRole => "invalid-terminal-role",
            Self::InvalidMathExtension => "invalid-math-extension",
        }
    }
}

/// Configuration error that never contains authored attribute values.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfigError {
    /// Stable error category.
    pub code: ConfigErrorCode,
    /// Schema field associated with the error, when available.
    pub field: Option<String>,
    message: &'static str,
}

impl ConfigError {
    // serde errors can quote the rejected value. Report only where parsing failed.
    pub(crate) fn json(error: &serde_json::Error, path: &str) -> Self {
        let error_at = if error.is_data() && !matches!(path, "" | ".") {
            path.to_owned()
        } else {
            format!("line {}, column {}", error.line(), error.column())
        };
        Self::new(ConfigErrorCode::InvalidJson, "invalid configuration JSON").at(error_at)
    }

    pub const fn new(code: ConfigErrorCode, message: &'static str) -> Self {
        Self {
            code,
            field: None,
            message,
        }
    }

    pub fn at(mut self, field: impl Into<String>) -> Self {
        let path = field.into();
        self.field = Some(if path.len() > 256 || path.contains(char::is_control) {
            "invalid field".to_owned()
        } else {
            path
        });
        self
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(field) = &self.field {
            write!(
                formatter,
                "configuration {} at {field}: {}",
                self.code.as_str(),
                self.message
            )
        } else {
            write!(
                formatter,
                "configuration {}: {}",
                self.code.as_str(),
                self.message
            )
        }
    }
}

impl Error for ConfigError {}
