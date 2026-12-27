#[derive(Debug, Eq, PartialEq)]
pub(crate) struct Outcome {
    pub(crate) output: String,
}

pub(crate) fn run_project(snapshot: &adocweave_project::ProjectConfigSnapshot) -> Outcome {
    let config = &snapshot.config;
    let analysis = config.analysis();
    let attributes = analysis
        .attributes
        .iter()
        .map(|(name, value)| {
            (
                name.clone(),
                serde_json::json!({ "state": if value.is_some() { "set" } else { "unset" } }),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    let path = |path: &std::path::Path| path.to_string_lossy().into_owned();
    let limits = config.resource_limits();
    let format = config.format();
    let terminal = config.terminal();
    Outcome {
        output: serde_json::to_string_pretty(&serde_json::json!({
            "schemaVersion": config.schema_version(),
            "source": snapshot.path.as_deref().map(path),
            "settings": config.effective_settings(),
            "project": {
                "attributes": attributes,
                "maxLintDiagnostics": analysis.diagnostics.lint.max_diagnostics,
                "resources": {
                    "include": config.include_enabled(),
                    "roots": config.resource_roots().iter().map(|value| path(value)).collect::<Vec<_>>(),
                    "maxFiles": limits.max_files,
                    "maxTotalBytes": limits.max_total_bytes,
                    "maxResourceBytes": limits.max_resource_bytes,
                },
                "localTargets": {
                    "enabled": config.local_targets_enabled(),
                    "projectRoot": config.local_target_root().map(path),
                },
                "format": {
                    "newline": match format.newline {
                        adocweave_core::output::formatter::NewlineStyle::Lf => "lf",
                        adocweave_core::output::formatter::NewlineStyle::CrLf => "crlf",
                    },
                    "finalNewline": format.final_newline,
                    "maxConsecutiveBlankLines": format.max_consecutive_blank_lines,
                },
                "terminal": {
                    "theme": terminal.theme,
                    "colors": terminal.colors,
                },
                "math": {
                    "extensions": config.math_extensions(),
                },
                "stylesheetFiles": config.stylesheet_files().iter().map(|value| path(value)).collect::<Vec<_>>(),
                "stylesheetUrls": config.stylesheet_urls(),
            }
        }))
        .expect("resolved configuration is serializable"),
    }
}
