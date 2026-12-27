use std::fs;
use std::path::Path;

use adocweave_core::output::diagnostics::{LINT_RULES, LintConfig};
use adocweave_core::output::terminal::TerminalRole;
use jsonschema::Draft;
use schemars::generate::SchemaSettings;
use serde_json::{Map, Value, json};

use super::{ProjectConfig, SCHEMA_VERSION};
use crate::ProjectResourceLimits;
use adocweave_settings::ConfigFile;

const SCHEMA_PATH: &str = "config/adocweave.schema.json";
const SCHEMA_ID: &str = "https://github.com/KeishiS/adocweave/config/adocweave.schema.json";

fn repository_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("crate must be inside the repository")
}

fn object_at<'a>(schema: &'a mut Value, pointer: &str) -> &'a mut Map<String, Value> {
    schema
        .pointer_mut(pointer)
        .unwrap_or_else(|| panic!("generated schema has no {pointer}"))
        .as_object_mut()
        .unwrap_or_else(|| panic!("generated schema value at {pointer} is not an object"))
}

fn replace(schema: &mut Value, pointer: &str, value: Value) {
    *schema
        .pointer_mut(pointer)
        .unwrap_or_else(|| panic!("generated schema has no {pointer}")) = value;
}

/// Settings may be omitted, but explicit null is rejected by the file decoder.
fn remove_null_values(value: &mut Value) {
    match value {
        Value::Array(values) => {
            for value in values {
                remove_null_values(value);
            }
        }
        Value::Object(object) => {
            for value in object.values_mut() {
                remove_null_values(value);
            }
            if object.get("default").is_some_and(Value::is_null) {
                object.remove("default");
            }
            if let Some(values) = object.get_mut("enum").and_then(Value::as_array_mut) {
                values.retain(|value| !value.is_null());
            }
            let sole_type = object
                .get_mut("type")
                .and_then(Value::as_array_mut)
                .and_then(|values| {
                    values.retain(|value| value != "null");
                    (values.len() == 1).then(|| values[0].clone())
                });
            if let Some(value) = sole_type {
                object.insert("type".into(), value);
            }
        }
        _ => {}
    }
}

fn generated_schema() -> Value {
    let mut root = SchemaSettings::draft2020_12()
        .with(|settings| settings.inline_subschemas = true)
        .into_generator()
        .into_root_schema_for::<ConfigFile>();
    let root = root.as_object_mut().expect("root schema object");
    root.insert("$id".into(), SCHEMA_ID.into());
    root.insert("title".into(), "AdocWeave project configuration".into());
    let mut schema = Value::Object(std::mem::take(root));
    remove_null_values(&mut schema);
    replace(
        &mut schema,
        "/properties/schemaVersion",
        json!({ "type": "integer", "const": SCHEMA_VERSION }),
    );

    let settings = &mut schema["properties"]["settings"];
    let lint = LintConfig::default();
    for (name, default) in [
        ("maxLineLength", lint.max_line_length),
        ("maxConsecutiveBlankLines", lint.max_consecutive_blank_lines),
    ] {
        replace(
            settings,
            &format!("/properties/lint/properties/{name}"),
            json!({ "type": "integer", "minimum": 1, "maximum": u32::MAX, "default": default }),
        );
    }
    let mut rules: Vec<_> = LINT_RULES.iter().map(|rule| rule.id.as_str()).collect();
    rules.sort_unstable();
    object_at(settings, "/properties/lint/properties/rules")
        .insert("propertyNames".into(), json!({ "enum": rules }));
    replace(
        settings,
        "/properties/html/properties/roles/items",
        json!({ "type": "string", "pattern": "^[A-Za-z0-9_-]+$" }),
    );

    let project = &mut schema["properties"]["project"];
    replace(
        project,
        "/properties/attributes/additionalProperties",
        json!({
            "type": "object",
            "additionalProperties": false,
            "properties": {
                "value": { "type": "string" },
                "unset": { "const": true }
            },
            "oneOf": [{ "required": ["value"] }, { "required": ["unset"] }]
        }),
    );
    replace(
        project,
        "/properties/maxLintDiagnostics",
        json!({
            "type": "integer", "minimum": 1, "maximum": u32::MAX, "default": lint.max_diagnostics
        }),
    );
    object_at(project, "/properties/terminal/properties/colors").insert(
        "propertyNames".into(),
        json!({ "enum": TerminalRole::NAMES }),
    );
    let limits = ProjectResourceLimits::default();
    for (name, maximum) in [
        ("maxFiles", limits.max_files as u64),
        ("maxTotalBytes", limits.max_total_bytes),
        ("maxResourceBytes", limits.max_resource_bytes),
    ] {
        replace(
            project,
            &format!("/properties/resources/properties/{name}"),
            json!({ "type": "integer", "minimum": 1, "maximum": maximum, "default": maximum }),
        );
    }
    for field in [
        "/properties/resources/properties/roots/items",
        "/properties/localTargets/properties/projectRoot",
        "/properties/stylesheetFiles/items",
    ] {
        replace(
            project,
            field,
            json!({
                "type": "string",
                "pattern": r"^(?![A-Za-z]:)(?!/)(?!.*(?:^|/)\.\.(?:/|$))[^\\\x00]+$"
            }),
        );
    }
    object_at(project, "/properties/localTargets").insert(
        "allOf".into(),
        json!([{
            "if": { "properties": { "enabled": { "const": true } }, "required": ["enabled"] },
            "then": { "required": ["projectRoot"] }
        }]),
    );
    replace(
        project,
        "/properties/format/properties/maxConsecutiveBlankLines",
        json!({
            "type": "integer", "minimum": 1, "maximum": u32::MAX,
            "default": adocweave_core::output::formatter::FormatConfig::default().max_consecutive_blank_lines
        }),
    );
    object_at(project, "/properties/math/properties/extensions")
        .insert("uniqueItems".into(), true.into());

    schema
}

fn generated_schema_text() -> String {
    let mut text = serde_json::to_string_pretty(&generated_schema())
        .expect("serialize project configuration schema");
    text.push('\n');
    text
}

#[test]
fn removing_null_keeps_json_schema_keyword_shapes() {
    let mut schema = json!({
        "enum": [null, "only"],
        "type": ["null", "string"]
    });

    remove_null_values(&mut schema);

    assert_eq!(schema, json!({ "enum": ["only"], "type": "string" }));
}

#[test]
fn project_config_schema_is_current_and_valid() {
    let generated = generated_schema_text();
    let checked_in = fs::read_to_string(repository_root().join(SCHEMA_PATH))
        .expect("checked-in project configuration schema")
        .replace("\r\n", "\n");
    assert_eq!(
        checked_in, generated,
        "run `cargo test -p adocweave-project regenerate_project_config_schema -- --ignored`"
    );
    assert!(jsonschema::meta::is_valid(&generated_schema()));
}

#[test]
fn generated_schema_covers_the_configuration_contract() {
    let schema = generated_schema();
    let validator = jsonschema::options()
        .with_draft(Draft::Draft202012)
        .build(&schema)
        .expect("compile generated schema");
    let shared_cases = vec![
        ("minimal", json!({ "schemaVersion": SCHEMA_VERSION }), true),
        (
            "repository settings",
            serde_json::from_str(include_str!("../../../../.adocweave.json")).unwrap(),
            true,
        ),
        (
            "shared CLI and WebAssembly example",
            serde_json::from_str(include_str!(
                "../../../../fixtures/config/portable/.adocweave.json"
            ))
            .unwrap(),
            true,
        ),
        (
            "math extensions",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "math": {"extensions": ["mathtools", "color"]} } }),
            true,
        ),
        (
            "empty math extensions",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "math": {"extensions": []} } }),
            true,
        ),
        (
            "unknown math extension",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "math": {"extensions": ["ams"]} } }),
            false,
        ),
        (
            "duplicate math extension",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "math": {"extensions": ["color", "color"]} } }),
            false,
        ),
        (
            "resource roots",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "roots": ["docs", "docs/api"] } } }),
            true,
        ),
        (
            "stylesheet file",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "stylesheetFiles": ["styles/manual.css"] } }),
            true,
        ),
        (
            "disabled local targets without root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "enabled": false } } }),
            true,
        ),
        (
            "enabled local targets with root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "enabled": true, "projectRoot": "docs" } } }),
            true,
        ),
        (
            "terminal theme and colors",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "terminal": { "theme": "light", "colors": { "heading": "blue" } } } }),
            true,
        ),
        (
            "terminal color for a role that does not exist",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "terminal": { "colors": { "heading-1": "blue" } } } }),
            false,
        ),
        (
            "terminal color a terminal has no name for",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "terminal": { "colors": { "heading": "#00ff00" } } } }),
            false,
        ),
        (
            "equal resource limits",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "maxTotalBytes": 1000, "maxResourceBytes": 1000 } } }),
            true,
        ),
        (
            "parent resource root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "roots": ["../escape"] } } }),
            false,
        ),
        (
            "absolute resource root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "roots": ["/abs"] } } }),
            false,
        ),
        (
            "resource root with drive name",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "roots": ["C:/docs"] } } }),
            false,
        ),
        (
            "resource root with platform-specific separator",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "roots": ["docs\\api"] } } }),
            false,
        ),
        (
            "absolute project root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "projectRoot": "/abs" } } }),
            false,
        ),
        (
            "parent project root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "projectRoot": "../escape" } } }),
            false,
        ),
        (
            "project root with drive name",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "projectRoot": "C:/docs" } } }),
            false,
        ),
        (
            "project root with platform-specific separator",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "projectRoot": "docs\\api" } } }),
            false,
        ),
        (
            "absolute stylesheet file",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "stylesheetFiles": ["/abs/style.css"] } }),
            false,
        ),
        (
            "parent stylesheet file",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "stylesheetFiles": ["../style.css"] } }),
            false,
        ),
        (
            "stylesheet file with drive name",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "stylesheetFiles": ["C:/styles/manual.css"] } }),
            false,
        ),
        (
            "stylesheet file with platform-specific separator",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "stylesheetFiles": ["styles\\manual.css"] } }),
            false,
        ),
        (
            "enabled local targets without root",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "localTargets": { "enabled": true } } }),
            false,
        ),
        (
            "unknown field",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "unknown-section": { "value": 1 } } }),
            false,
        ),
        (
            "unsupported schema version",
            json!({ "schemaVersion": 1 }),
            false,
        ),
    ];

    for (name, config, accepted) in shared_cases {
        assert_eq!(validator.is_valid(&config), accepted, "schema: {name}");
        let source = config.to_string();
        assert_eq!(
            ProjectConfig::parse(&source, Path::new("/workspace")).is_ok(),
            accepted,
            "runtime: {name}"
        );
    }

    let (name, config) = (
        "resource limit exceeds total",
        json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "maxTotalBytes": 1000, "maxResourceBytes": 1001 } } }),
    );
    assert!(validator.is_valid(&config), "schema: {name}");
    let source = config.to_string();
    assert!(
        ProjectConfig::parse(&source, Path::new("/workspace")).is_err(),
        "runtime: {name}"
    );
}

#[test]
fn generated_schema_enforces_types_enums_and_single_field_limits() {
    let schema = generated_schema();
    let validator = jsonschema::options()
        .with_draft(Draft::Draft202012)
        .build(&schema)
        .expect("compile generated schema");
    let resource_limits = ProjectResourceLimits::default();
    let invalid = vec![
        ("missing schema version", json!({})),
        (
            "null settings",
            json!({"schemaVersion": 3, "settings": null}),
        ),
        (
            "null attribute",
            json!({"schemaVersion": 3, "project": {"attributes": {"x": {"value": null}}}}),
        ),
        (
            "zero native limit",
            json!({"schemaVersion": 3, "project": {"maxLintDiagnostics": 0}}),
        ),
        (
            "misplaced native limit",
            json!({"schemaVersion": 3, "settings": {"lint": {"maxDiagnostics": 1}}}),
        ),
        (
            "invalid document mode",
            json!({"schemaVersion": 3, "settings": {"html": {"documentMode": "article"}}}),
        ),
        ("schema version type", json!({ "schemaVersion": "2" })),
        (
            "optional field cannot be null",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "format": { "newline": null } } }),
        ),
        (
            "nested unknown field",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "unknown": true } }),
        ),
        (
            "syntax enum",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "syntaxMode": "lenient" } }),
        ),
        (
            "severity enum",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "lint": { "rules": { "line-too-long": { "severity": "fatal" } } } } }),
        ),
        (
            "newline enum",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "format": { "newline": "native" } } }),
        ),
        (
            "unknown lint rule",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "lint": { "rules": { "unknown": {} } } } }),
        ),
        (
            "zero lint limit",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "lint": { "maxLineLength": 0 } } }),
        ),
        (
            "resource file ceiling",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "maxFiles": resource_limits.max_files + 1 } } }),
        ),
        (
            "resource total ceiling",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "maxTotalBytes": resource_limits.max_total_bytes + 1 } } }),
        ),
        (
            "resource item ceiling",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "maxResourceBytes": resource_limits.max_resource_bytes + 1 } } }),
        ),
        (
            "zero format limit",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "format": { "maxConsecutiveBlankLines": 0 } } }),
        ),
        (
            "invalid HTML role",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "html": { "roles": ["not valid"] } } }),
        ),
        (
            "ambiguous attribute",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "attributes": { "release": { "value": "draft", "unset": true } } } }),
        ),
    ];
    for (name, config) in invalid {
        assert!(!validator.is_valid(&config), "schema accepted {name}");
        assert!(
            adocweave_settings::parse(&config.to_string()).is_err(),
            "runtime accepted {name}"
        );
    }

    for (name, config) in [
        (
            "resource roots may repeat because the runtime preserves them",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "resources": { "roots": ["docs", "docs"] } } }),
        ),
        (
            "empty stylesheet URL remains a runtime value",
            json!({ "schemaVersion": SCHEMA_VERSION, "project": { "stylesheetUrls": [""] } }),
        ),
        (
            "single lint rule field",
            json!({ "schemaVersion": SCHEMA_VERSION, "settings": { "lint": { "rules": { "line-too-long": { "enabled": false } } } } }),
        ),
    ] {
        assert!(validator.is_valid(&config), "schema rejected {name}");
        assert!(
            adocweave_settings::parse(&config.to_string()).is_ok(),
            "runtime rejected {name}"
        );
    }
}

#[test]
#[ignore = "maintainer command that updates the checked-in schema"]
fn regenerate_project_config_schema() {
    fs::write(repository_root().join(SCHEMA_PATH), generated_schema_text())
        .expect("write project configuration schema");
}
