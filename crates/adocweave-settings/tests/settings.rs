use adocweave_core::output::diagnostics::{LINT_RULES, Severity};
use adocweave_core::output::html::{HtmlDocumentMode, RenderPolicy};
use adocweave_core::{AnalysisOptions, SyntaxMode};
use adocweave_settings::{ConfigErrorCode, MAX_CONFIG_BYTES, Settings, parse};
use serde_json::json;

#[test]
fn all_rule_fields_inherit_independently() {
    for descriptor in LINT_RULES {
        let name = descriptor.id.as_str();
        for enabled in [None, Some(true), Some(false)] {
            for severity in [None, Some("error"), Some("hint")] {
                let mut rule = json!({});
                if let Some(value) = enabled {
                    rule["enabled"] = json!(value);
                }
                if let Some(value) = severity {
                    rule["severity"] = json!(value);
                }
                let settings = json!({"lint":{"rules":{name:rule}}});
                let layer: Settings = serde_json::from_value(settings.clone()).unwrap();
                assert_eq!(serde_json::to_value(&layer).unwrap(), settings);
                let mut analysis = AnalysisOptions::default();
                let mut html = RenderPolicy::default();
                let initial = analysis.diagnostics.lint.rule(descriptor.id);
                layer.apply(&mut analysis, &mut html).unwrap();
                let actual = analysis.diagnostics.lint.rule(descriptor.id);
                assert_eq!(actual.enabled, enabled.unwrap_or(initial.enabled), "{name}");
                assert_eq!(
                    actual.severity,
                    match severity {
                        Some("error") => Severity::Error,
                        Some("hint") => Severity::Hint,
                        _ => initial.severity,
                    },
                    "{name}"
                );
            }
        }
    }
}

#[test]
fn optional_settings_apply_without_resetting_other_fields() {
    let file = parse(r#"{
        "schemaVersion": 3,
        "settings": {
            "syntaxMode": "strict",
            "lint": { "rules": { "macro-boundary": { "severity": "error" } }, "maxLineLength": 120 },
            "html": { "roles": ["memo", "memo"], "documentMode": "complete", "renderUiMacros": true }
        }
    }"#).unwrap();
    let mut analysis = AnalysisOptions::default();
    let mut html = RenderPolicy::default();
    file.settings.apply(&mut analysis, &mut html).unwrap();
    let id = adocweave_core::output::diagnostics::lint_rule("macro-boundary")
        .unwrap()
        .id;
    assert!(!analysis.diagnostics.lint.rule(id).enabled);
    assert_eq!(html.roles.allowed.len(), 1);

    let overrides: Settings = serde_json::from_value(json!({
        "lint": {"rules": {"macro-boundary": {"enabled": true}}},
        "html": {"roles": [], "renderUiMacros": false}
    }))
    .unwrap();
    overrides.apply(&mut analysis, &mut html).unwrap();
    let rule = analysis.diagnostics.lint.rule(id);
    assert!(rule.enabled);
    assert_eq!(rule.severity, Severity::Error);
    assert_eq!(analysis.syntax.syntax_mode, SyntaxMode::Strict);
    assert_eq!(analysis.diagnostics.lint.max_line_length, 120);
    assert!(html.roles.allowed.is_empty());
    assert!(!html.render_ui_macros);
    assert_eq!(html.document_mode, HtmlDocumentMode::Complete);
    let effective = Settings::effective(&analysis, &html);
    let mut next_analysis = AnalysisOptions::default();
    let mut next_html = RenderPolicy::default();
    effective.apply(&mut next_analysis, &mut next_html).unwrap();
    assert_eq!(analysis, next_analysis);
    assert_eq!(html, next_html);
}

#[test]
fn portable_output_keeps_only_explicit_settings_and_native_group_names() {
    let text = include_str!("../../../fixtures/config/portable/.adocweave.json");
    let value: serde_json::Value = serde_json::from_str(text).unwrap();
    let portable = parse(text).unwrap().portable();
    assert_eq!(
        serde_json::to_value(portable).unwrap(),
        json!({"settings":value["settings"],"projectOnly":["project.format"]})
    );
    let file = parse(
        r#"{
       "schemaVersion":3,
       "project":{
           "stylesheetFiles":["private.css"],
           "attributes":{"private":{"value":"secret"}},
           "maxLintDiagnostics":1001
       }
    }"#,
    )
    .unwrap();
    assert_eq!(
        serde_json::to_value(file.portable()).unwrap(),
        json!({
            "settings":{}, "projectOnly":["project.attributes","project.maxLintDiagnostics","project.stylesheetFiles"]
        })
    );
}

#[test]
fn rejects_ambiguous_input_before_removing_native_fields() {
    for text in [
        r#"{"schemaVersion":3,"schemaVersion":3}"#,
        r#"{"schemaVersion":3,"settings":{"html":{"roles":[],"roles":[]}}}"#,
        r#"{"schemaVersion":3,"settings":{"lint":{"rules":{"macro-boundary":{},"\u006dacro-boundary":{}}}}}"#,
        r#"{"schemaVersion":3,"project":{"attributes":{"key":{"value":"a"},"key":{"value":"b"}}}}"#,
        r#"{"schemaVersion":3,"project":{"terminal":{"colors":{"heading":"blue","heading":"red"}}}}"#,
        r#"{"schemaVersion":3,"settings":{"html":null}}"#,
        r#"{"schemaVersion":3,"settings":{"lint":{"rules":{"macro-boundary":{"enabled":null}}}}}"#,
        r#"{"schemaVersion":3,"project":{"format":{"newline":null}}}"#,
        r#"{"schemaVersion":3,"settings":{"html":{"unknown":true}}}"#,
        r#"{"schemaVersion":3,"settings":{"lint":{"maxDiagnostics":0}}}"#,
        r#"{"schemaVersion":3,"project":{"stylesheetFiles":["../style.css"]}}"#,
        r#"{"schemaVersion":3,"project":{"resources":{"roots":["/absolute"]}}}"#,
        r#"{"schemaVersion":3,"project":{"localTargets":{"enabled":true}}}"#,
        r#"{"schemaVersion":3,"settings":{}} {}"#,
        r#"{"schemaVersion":3,"settings":[]}"#,
        r#"{"schemaVersion":3,"project":{"format":[]}}"#,
        r#"{"schemaVersion":3,"settings":{"lint":{"rules":{"macro-boundary":[]}}}}"#,
        r#"{"schemaVersion":3,"settings":{"syntaxMode":{"strict":null}}}"#,
        r#"{"schemaVersion":3,"settings":{"lint":{"rules":{"macro-boundary":{"severity":{"error":null}}}}}}"#,
        r#"{"schemaVersion":3,"project":{"math":{"extensions":[{"color":null}]}}}"#,
        "[3,{},{}]",
        "{}",
    ] {
        assert!(parse(text).is_err(), "accepted {text}");
    }
}

#[test]
fn error_locations_do_not_echo_values() {
    for (json, code, field) in [
        (
            r#"{"schemaVersion":3,"unknown":true}"#,
            ConfigErrorCode::InvalidJson,
            "unknown",
        ),
        (
            r#"{"schemaVersion":2}"#,
            ConfigErrorCode::UnsupportedSchema,
            "schemaVersion",
        ),
        (
            r#"{"schemaVersion":3,"settings":{"lint":{"rules":{"invalid":{}}}}}"#,
            ConfigErrorCode::InvalidRule,
            "settings.lint.rules.invalid",
        ),
        (
            r#"{"schemaVersion":3,"settings":{"html":{"roles":["ok","not allowed"]}}}"#,
            ConfigErrorCode::InvalidRole,
            "settings.html.roles[1]",
        ),
        (
            r#"{"schemaVersion":3,"settings":{"lint":{"maxLineLength":0}}}"#,
            ConfigErrorCode::InvalidLimit,
            "settings.lint.maxLineLength",
        ),
        (
            r#"{"schemaVersion":3,"project":{"format":{"newline":"SECRET"}}}"#,
            ConfigErrorCode::InvalidJson,
            "project.format.newline",
        ),
    ] {
        let error = parse(json).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.field.as_deref(), Some(field));
        assert!(!error.to_string().contains("SECRET"));
    }
    let error =
        parse("{\n\"schemaVersion\":3, \"project\":{ \"attributes\": \"SECRET\" \n").unwrap_err();
    assert!(!error.to_string().contains("SECRET"));
    assert!(
        parse("{\n\"schemaVersion\":")
            .unwrap_err()
            .to_string()
            .contains("line 2")
    );
}

#[test]
fn bounds_apply_to_the_whole_utf8_document() {
    let mut source =
        r#"{"schemaVersion":3,"project":{"attributes":{"x":{"value":"例"}}}}"#.to_owned();
    source.push_str(&" ".repeat(MAX_CONFIG_BYTES - source.len()));
    assert!(parse(&source).is_ok());
    source.push(' ');
    assert_eq!(
        parse(&source).unwrap_err().code,
        ConfigErrorCode::InvalidLimit
    );
    let nested = format!(
        r#"{{"schemaVersion":3,"settings":{}true{}}}"#,
        "[".repeat(200),
        "]".repeat(200)
    );
    assert!(parse(&nested).is_err());
}
