//! Project snapshots resolve application settings only after the configuration
//! has been selected and read through the request's filesystem authority.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use adocweave_core::AnalysisOptions;
use adocweave_core::output::formatter::{FormatConfig, NewlineStyle};
use adocweave_core::output::html::RenderPolicy;
use adocweave_core::preprocess::PreprocessOptions;
pub(crate) use adocweave_settings::FILE_NAME;
use adocweave_settings::project::{MathExtension, Newline, TerminalColor, TerminalTheme};
use adocweave_settings::{ConfigError, ConfigErrorCode, SCHEMA_VERSION};
use sha2::{Digest, Sha256};

#[cfg(test)]
mod schema;

/// Parsed configuration content fixed by project processing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct LoadedProjectConfig {
    pub(crate) path: PathBuf,
    pub(crate) content_sha256: [u8; 32],
    pub(crate) config: ProjectConfig,
}

impl LoadedProjectConfig {
    /// Parses text already read through the request's project authority.
    pub(crate) fn from_utf8_source(path: PathBuf, source: &str) -> Result<Self, ConfigError> {
        let directory = path.parent().ok_or_else(|| {
            ConfigError::new(
                ConfigErrorCode::ReadFailed,
                "the project file has no parent directory",
            )
        })?;
        let content_sha256 = Sha256::digest(source.as_bytes()).into();
        let config = ProjectConfig::parse(source, directory)?;
        Ok(Self {
            path,
            content_sha256,
            config,
        })
    }
}

/// Include policy and bounded local resource settings.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ResourceSettings {
    /// Whether include preprocessing is enabled.
    pub(crate) include: bool,
    /// Configuration-relative roots proposed to the host policy.
    pub(crate) roots: Vec<PathBuf>,
    /// Resource limits no greater than built-in ceilings.
    pub(crate) limits: crate::ProjectResourceLimits,
}

/// Include preprocessing is on unless a project turns it off.
///
/// `include::` is part of the document, not an extension of it: a manual split
/// across files is one document that happens to live in several. Reading it as
/// separate files produces diagnostics about text that is not there. What the
/// setting still decides is the reachable set, through `roots` and the host
/// filesystem boundary, so turning this on grants no path that was closed.
impl Default for ResourceSettings {
    fn default() -> Self {
        Self {
            include: true,
            roots: Vec::new(),
            limits: crate::ProjectResourceLimits::default(),
        }
    }
}

/// Local target validation settings.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct LocalTargetSettings {
    /// Whether local target validation is enabled.
    pub(crate) enabled: bool,
    /// Configuration-relative project root proposed to the host policy.
    pub(crate) project_root: Option<PathBuf>,
}

/// Complete-document rendering and stylesheet settings.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct HtmlSettings {
    /// Deterministic HTML rendering policy.
    pub(crate) policy: RenderPolicy,
    /// Configuration-relative stylesheet files.
    pub(crate) stylesheet_files: Vec<PathBuf>,
    /// Authored stylesheet URLs, subject to the active URL policy.
    pub(crate) stylesheet_urls: Vec<String>,
}

/// Terminal reading settings.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TerminalSettings {
    /// The palette a host starts from, when the configuration names one.
    pub theme: Option<TerminalTheme>,
    /// Colors chosen for named roles, which override the palette.
    pub colors: BTreeMap<String, TerminalColor>,
}

/// Effective project configuration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectConfig {
    /// Parsed schema version.
    pub(crate) schema_version: u32,
    /// Core syntax, attribute, and diagnostic options.
    pub(crate) analysis: AnalysisOptions,
    /// Include preprocessing options sharing analysis attributes and expansion limits.
    pub(crate) preprocess: PreprocessOptions,
    /// Local resource settings.
    pub(crate) resources: ResourceSettings,
    /// Local target validation settings.
    pub(crate) local_targets: LocalTargetSettings,
    /// Formatter settings.
    pub(crate) format: FormatConfig,
    /// Whether `project.format.newline` was present in the project file.
    pub(crate) format_newline_explicit: bool,
    /// Whether `project.format.finalNewline` was present in the project file.
    pub(crate) format_final_newline_explicit: bool,
    /// HTML and stylesheet settings.
    pub(crate) html: HtmlSettings,
    /// Terminal reading settings.
    pub(crate) terminal: TerminalSettings,
    /// Optional bundled TeX extensions in deterministic order.
    pub(crate) math_extensions: Vec<MathExtension>,
}

impl Default for ProjectConfig {
    fn default() -> Self {
        let resources = ResourceSettings::default();
        let preprocess = PreprocessOptions {
            enable_includes: resources.include,
            ..PreprocessOptions::default()
        };
        Self {
            schema_version: SCHEMA_VERSION,
            analysis: AnalysisOptions::default(),
            preprocess,
            resources,
            local_targets: LocalTargetSettings::default(),
            format: FormatConfig::default(),
            format_newline_explicit: false,
            format_final_newline_explicit: false,
            html: HtmlSettings::default(),
            terminal: TerminalSettings::default(),
            math_extensions: Vec::new(),
        }
    }
}

impl ProjectConfig {
    pub(crate) fn parse(source: &str, directory: &Path) -> Result<Self, ConfigError> {
        let file = adocweave_settings::parse(source)?;
        let mut resolved = Self::default();
        file.settings
            .apply(&mut resolved.analysis, &mut resolved.html.policy)?;
        let project = file.project;
        if let Some(maximum) = project.max_lint_diagnostics {
            resolved.analysis.diagnostics.lint.max_diagnostics = maximum as usize;
        }
        if let Some(attributes) = project.attributes {
            for (name, attr) in attributes {
                resolved.analysis.attributes.insert(name, attr.value);
            }
        }
        resolved.preprocess.attributes = resolved.analysis.attributes.clone();
        resolved.preprocess.max_attribute_expansion_depth = resolved
            .analysis
            .syntax
            .limits
            .max_attribute_expansion_depth;
        resolved.preprocess.max_attribute_expansion_bytes = resolved
            .analysis
            .syntax
            .limits
            .max_attribute_expansion_bytes;
        let paths = |values: Option<Vec<String>>| {
            values
                .into_iter()
                .flatten()
                .map(|p| directory.join(p))
                .collect()
        };
        if let Some(resources) = project.resources {
            resolved.resources.limits = resources.limits();
            resolved.resources.roots = paths(resources.roots);
            if let Some(include) = resources.include {
                resolved.resources.include = include;
            }
        }
        resolved.preprocess.enable_includes = resolved.resources.include;
        resolved.preprocess.max_total_bytes =
            u32::try_from(resolved.resources.limits.max_total_bytes)
                .expect("validated project byte limit fits u32");
        if let Some(local) = project.local_targets {
            resolved.local_targets.enabled = local.enabled.unwrap_or_default();
            resolved.local_targets.project_root =
                local.project_root.map(|path| directory.join(path));
        }
        if let Some(format) = project.format {
            if let Some(newline) = format.newline {
                resolved.format_newline_explicit = true;
                resolved.format.newline = match newline {
                    Newline::Lf => NewlineStyle::Lf,
                    Newline::CrLf => NewlineStyle::CrLf,
                };
            }
            if let Some(final_newline) = format.final_newline {
                resolved.format_final_newline_explicit = true;
                resolved.format.final_newline = final_newline;
            }
            if let Some(max) = format.max_consecutive_blank_lines {
                resolved.format.max_consecutive_blank_lines = max as usize;
            }
        }
        resolved.html.stylesheet_files = paths(project.stylesheet_files);
        resolved.html.stylesheet_urls = project.stylesheet_urls.unwrap_or_default();
        if let Some(terminal) = project.terminal {
            resolved.terminal = TerminalSettings {
                theme: terminal.theme,
                colors: terminal.colors.unwrap_or_default(),
            };
        }
        if let Some(extensions) = project.math.and_then(|math| math.extensions) {
            resolved.math_extensions = extensions;
            resolved.math_extensions.sort_unstable();
        }
        Ok(resolved)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn math_extensions_normalize_and_preserve_empty_defaults() {
        for source in [
            r#"{"schemaVersion":3}"#,
            r#"{"schemaVersion":3,"project":{"math":{"extensions":[]}}}"#,
        ] {
            assert!(
                super::ProjectConfig::parse(source, std::path::Path::new("."))
                    .unwrap()
                    .math_extensions()
                    .is_empty()
            );
        }
        let config = super::ProjectConfig::parse(
            r#"{"schemaVersion":3,"project":{"math":{"extensions":["mathtools","cancel","color"]}}}"#,
            std::path::Path::new("."),
        )
        .unwrap();
        assert_eq!(
            config.math_extensions(),
            &[
                super::MathExtension::Color,
                super::MathExtension::Cancel,
                super::MathExtension::Mathtools
            ]
        );
        assert_eq!(
            serde_json::to_value(config.math_extensions()).unwrap(),
            serde_json::json!(["color", "cancel", "mathtools"])
        );
        for extension in config.math_extensions() {
            assert_eq!(
                serde_json::from_value::<super::MathExtension>(serde_json::json!(
                    extension.as_str()
                ))
                .unwrap(),
                *extension
            );
        }
    }

    #[test]
    fn invalid_math_extensions_are_rejected() {
        let duplicate =
            r#"{"schemaVersion":3,"project":{"math":{"extensions":["cancel","cancel"]}}}"#;
        let error = ProjectConfig::parse(duplicate, Path::new(".")).unwrap_err();
        assert_eq!(error.code, ConfigErrorCode::InvalidMathExtension);
        assert_eq!(error.field.as_deref(), Some("project.math.extensions[1]"));
        let unknown = r#"{"schemaVersion":3,"project":{"math":{"extensions":["color","ams"]}}}"#;
        assert!(ProjectConfig::parse(unknown, Path::new(".")).is_err());
    }

    use super::*;
    use adocweave_core::SyntaxMode;
    use adocweave_core::output::diagnostics::{Severity, lint_rule};
    use adocweave_core::output::html::HtmlDocumentMode;
    #[test]
    fn strict_project_config_resolves_shared_consumer_options() {
        let config = ProjectConfig::parse(
            r#"{
  "schemaVersion": 3,
  "settings": {
    "syntaxMode": "strict",
    "lint": {
      "rules": {
        "macro-boundary": {
          "enabled": true,
          "severity": "error"
        },
        "trailing-whitespace": {
          "enabled": false,
          "severity": "hint"
        }
      }
    },
    "html": {
      "documentMode": "complete",
      "roles": [
        "definition",
        "theorem"
      ]
    }
  },
  "project": {
    "attributes": {
      "release": {
        "value": "draft"
      },
      "hidden": {
        "unset": true
      }
    },
    "resources": {
      "include": true,
      "roots": [
        "docs"
      ],
      "maxFiles": 20,
      "maxTotalBytes": 4096,
      "maxResourceBytes": 2048
    },
    "localTargets": {
      "enabled": true,
      "projectRoot": "docs"
    },
    "format": {
      "newline": "crlf",
      "finalNewline": false,
      "maxConsecutiveBlankLines": 2
    },
    "stylesheetFiles": [
      "styles/manual.css"
    ],
    "stylesheetUrls": [
      "https://example.test/manual.css"
    ]
  }
}"#,
            Path::new("/workspace"),
        )
        .expect("valid config");

        assert_eq!(config.analysis.syntax.syntax_mode, SyntaxMode::Strict);
        assert_eq!(
            config.analysis.attributes.get("release"),
            Some(&Some("draft".to_owned()))
        );
        assert_eq!(config.analysis.attributes.get("hidden"), Some(&None));
        assert_eq!(config.preprocess.attributes, config.analysis.attributes);
        assert_eq!(
            config.preprocess.max_attribute_expansion_depth,
            config.analysis.syntax.limits.max_attribute_expansion_depth
        );
        assert_eq!(
            config.preprocess.max_attribute_expansion_bytes,
            config.analysis.syntax.limits.max_attribute_expansion_bytes
        );
        assert!(
            config
                .analysis
                .diagnostics
                .lint
                .rule(lint_rule("macro-boundary").expect("known rule").id)
                .enabled
        );
        let trailing = config
            .analysis
            .diagnostics
            .lint
            .rule(lint_rule("trailing-whitespace").expect("known rule").id);
        assert!(!trailing.enabled);
        assert_eq!(trailing.severity, Severity::Hint);
        assert_eq!(config.resources.roots, [PathBuf::from("/workspace/docs")]);
        assert_eq!(
            config.resources.limits,
            crate::ProjectResourceLimits {
                max_files: 20,
                max_total_bytes: 4096,
                max_resource_bytes: 2048,
            }
        );
        assert_eq!(
            config.local_targets.project_root,
            Some(PathBuf::from("/workspace/docs"))
        );
        assert_eq!(config.format.newline, NewlineStyle::CrLf);
        assert!(!config.format.final_newline);
        assert_eq!(config.html.policy.document_mode, HtmlDocumentMode::Complete);
        assert!(config.html.policy.roles.allows("definition"));
        assert!(config.html.policy.roles.allows("theorem"));
        assert!(!config.html.policy.roles.allows("lemma"));
    }

    #[test]
    fn include_preprocessing_does_not_depend_on_the_project_file_existing() {
        // The trap this replaces: a project file added for an unrelated setting
        // used to turn include resolution off, because the parsed default said
        // false while a workspace without a project file said true.
        for source in [
            r#"{"schemaVersion":3}"#,
            r#"{"schemaVersion":3,"settings":{"lint":{"maxLineLength":100}}}"#,
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["docs"]}}}"#,
            r#"{"schemaVersion":3,"project":{"resources":{"include":true}}}"#,
        ] {
            let config = ProjectConfig::parse(source, Path::new("/workspace")).expect("valid");
            assert!(config.resources.include, "{source}");
            assert!(config.preprocess.enable_includes, "{source}");
        }

        let default = ProjectConfig::default();
        assert!(default.resources.include);
        assert!(default.preprocess.enable_includes);

        let disabled = ProjectConfig::parse(
            r#"{"schemaVersion":3,"project":{"resources":{"include":false}}}"#,
            Path::new("/workspace"),
        )
        .expect("valid");
        assert!(!disabled.resources.include);
        assert!(!disabled.preprocess.enable_includes);
    }

    #[test]
    fn html_roles_must_be_class_tokens() {
        let error = ProjectConfig::parse(
            r#"{"schemaVersion":3,"settings":{"html":{"roles":["ok","not ok"]}}}"#,
            Path::new("/workspace"),
        )
        .expect_err("invalid role");
        assert_eq!(error.code, ConfigErrorCode::InvalidRole);
        assert_eq!(error.field.as_deref(), Some("settings.html.roles[1]"));
    }

    #[test]
    fn rejects_unknown_fields_versions_rules_and_ambiguous_attributes() {
        for (source, code) in [
            (r#"{"schemaVersion":2}"#, ConfigErrorCode::UnsupportedSchema),
            (
                r#"{"schemaVersion":3,"unknown":true}"#,
                ConfigErrorCode::InvalidJson,
            ),
            (
                r#"{"schemaVersion":3,"settings":{"lint":{"rules":{"unknown":{"enabled":true}}}}}"#,
                ConfigErrorCode::InvalidRule,
            ),
            (
                r#"{"schemaVersion":3,"project":{"attributes":{"secret":{"value":"x","unset":true}}}}"#,
                ConfigErrorCode::InvalidAttribute,
            ),
            (
                r#"{"schemaVersion":3,"project":{"attributes":{"secret":{"value":"x","unset":false}}}}"#,
                ConfigErrorCode::InvalidAttribute,
            ),
        ] {
            assert_eq!(
                ProjectConfig::parse(source, Path::new("/workspace"))
                    .expect_err("invalid config")
                    .code,
                code
            );
        }
    }

    #[test]
    fn every_catalog_rule_is_accepted_by_project_configuration() {
        for descriptor in adocweave_core::output::diagnostics::LINT_RULES {
            let source = serde_json::json!({
                "schemaVersion": 3,
                "settings": {"lint": {"rules": {(descriptor.id.as_str()): {"enabled": false, "severity": "hint"}}}}
            }).to_string();
            let config =
                ProjectConfig::parse(&source, Path::new("/workspace")).unwrap_or_else(|error| {
                    panic!(
                        "catalog rule {} must be configurable: {error}",
                        descriptor.id.as_str()
                    )
                });
            let settings = config.analysis.diagnostics.lint.rule(descriptor.id);
            assert!(!settings.enabled, "{}", descriptor.id.as_str());
            assert_eq!(
                settings.severity,
                Severity::Hint,
                "{}",
                descriptor.id.as_str()
            );
        }
    }

    #[test]
    fn project_config_cannot_expand_host_authority() {
        for source in [
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["../private"]}}}"#,
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["/private"]}}}"#,
            r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":10001}}}"#,
            r#"{"schemaVersion":3,"project":{"resources":{"maxTotalBytes":10,"maxResourceBytes":11}}}"#,
        ] {
            assert!(ProjectConfig::parse(source, Path::new("/workspace")).is_err());
        }
    }

    #[test]
    fn configured_paths_use_portable_project_relative_syntax() {
        for source in [
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["C:/private"]}}}"#,
            r#"{"schemaVersion":3,"project":{"resources":{"roots":["C:\\private"]}}}"#,
            r#"{"schemaVersion":3,"project":{"localTargets":{"projectRoot":"\\server\\share"}}}"#,
            r#"{"schemaVersion":3,"project":{"stylesheetFiles":["styles\\manual.css"]}}"#,
        ] {
            let error = ProjectConfig::parse(source, Path::new("/workspace"))
                .expect_err("platform-specific path must be rejected");
            assert_eq!(error.code, ConfigErrorCode::InvalidPath, "{source}");
        }

        let config = ProjectConfig::parse(
            r#"{"schemaVersion":3,"project":{
                "resources":{"roots":["docs/api"]},
                "localTargets":{"projectRoot":"docs"},
                "stylesheetFiles":["styles/manual.css"]
            }}"#,
            Path::new("/workspace"),
        )
        .expect("portable relative paths");
        assert_eq!(
            config.resources.roots,
            [PathBuf::from("/workspace/docs/api")]
        );
        assert_eq!(
            config.local_targets.project_root,
            Some(PathBuf::from("/workspace/docs"))
        );
        assert_eq!(
            config.html.stylesheet_files,
            [PathBuf::from("/workspace/styles/manual.css")]
        );
    }

    #[test]
    fn errors_never_echo_attribute_values() {
        let error = ProjectConfig::parse(
            r#"{"schemaVersion":3,"project":{"attributes":{"secret":{"value":"do-not-log","unset":true}}}}"#,
            Path::new("/workspace"),
        )
        .expect_err("ambiguous attribute");
        assert!(!error.to_string().contains("do-not-log"));
    }
}
