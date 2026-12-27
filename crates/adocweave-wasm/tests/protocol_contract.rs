use adocweave_core::{CancellationToken, NeverCancel};
use adocweave_wasm::{AdocWeaveError, AnalyzeRequest, analyze_json, analyze_request, parse_config};
use serde_json::{Value, json};

fn analyze(value: Value) -> Result<Value, AdocWeaveError> {
    let request: AnalyzeRequest = serde_json::from_value(value).expect("valid request");
    analyze_request(request, &NeverCancel).and_then(|response| {
        serde_json::to_value(response).map_err(|error| AdocWeaveError {
            code: "analysis-failed".to_owned(),
            message: error.to_string(),
        })
    })
}

#[test]
fn math_notation_and_source_ranges_match_effective_attributes_and_explicit_macros() {
    let source = ":stem: tex\n\n数式 stem:[{x}] asciimath:[sqrt x]\n\n:stem!:\n\n[stem#energy]\n++++\nx < y\n++++\n";
    let response = analyze(json!({
        "source": { "text": source },
        "products": ["document", "html"]
    }))
    .expect("math response");
    let formulas = response["document"]["formulas"]
        .as_array()
        .expect("formulas");
    assert_eq!(
        formulas
            .iter()
            .map(|formula| formula["language"].as_str().expect("language"))
            .collect::<Vec<_>>(),
        ["latex", "asciimath", "asciimath"]
    );
    for formula in formulas {
        let range = &formula["contentRange"];
        let start = range["start"].as_u64().expect("range start") as usize;
        let end = range["end"].as_u64().expect("range end") as usize;
        assert_eq!(
            &source[start..end],
            formula["source"].as_str().expect("source")
        );
    }
    let html = response["html"].as_str().expect("HTML");
    assert!(html.contains("<pre id=\"energy\" class=\"math-asciimath\""));
    assert!(html.contains("x &lt; y"));
    assert!(!html.contains("<script"));

    let locked = analyze(json!({
        "source": { "text": source, "attributes": { "stem": "latex" } },
        "products": ["document", "html"],
        "policy": { "mathLanguages": ["asciimath"] }
    }))
    .expect("locked attribute and AsciiMath policy");
    assert_eq!(locked["document"]["formulas"][2]["language"], "latex");
    assert!(
        locked["html"]
            .as_str()
            .expect("HTML")
            .contains("data-math-language=\"asciimath\"")
    );
}

#[test]
fn request_requires_source_text_products_and_a_selected_product() {
    for value in [
        json!({ "products": ["html"] }),
        json!({ "source": { "text": "Text" } }),
    ] {
        assert!(serde_json::from_value::<AnalyzeRequest>(value).is_err());
    }

    for products in [json!([]), json!(["html", "html"])] {
        let request: AnalyzeRequest = serde_json::from_value(json!({
            "source": { "text": "Text" },
            "products": products
        }))
        .expect("syntactically valid request");
        assert_eq!(
            analyze_request(request, &NeverCancel)
                .expect_err("invalid products")
                .code,
            "invalid-request"
        );
    }
}

#[test]
fn unknown_fields_null_false_and_invalid_values_are_rejected() {
    for value in [
        json!({ "source": { "text": "Text", "unknown": 1 }, "products": ["html"] }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "unknown": 1 }),
        json!({ "source": { "text": "Text", "id": null }, "products": ["html"] }),
        json!({ "source": { "text": "Text" }, "products": { "html": true } }),
        json!({ "source": { "text": "Text" }, "products": { "diagnostics": {} } }),
        json!({ "source": { "text": "Text" }, "products": ["canonicalAst", "document"] }),
        json!({ "source": { "text": "Text" }, "products": [false] }),
        json!({ "source": { "text": "Text" }, "products": [{"html": null}] }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "policy": { "safeMode": { "safe": null } } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "policy": { "mathLanguages": [{ "latex": null }] } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "policy": { "renderDocumentTitle": null } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "settings": { "html": { "renderUiMacros": null } } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "overrides": { "html": { "preserveCjkMacroSpace": "true" } } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "policy": { "sectionHeadingLevel": "h3" } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "resources": null }),
        json!({ "source": { "text": "Text", "syntaxMode": "strict" }, "products": ["html"] }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "settings": { "syntaxMode": "unknown" } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "policy": { "activeUrls": { "unknown": true } } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "resources": { "allowedSchemes": ["https"] } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "settings": { "lint": { "maxDiagnostics": 5 } } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "overrides": { "html": { "activeUrls": {} } } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "settings": { "project": {} } }),
    ] {
        assert!(
            serde_json::from_value::<AnalyzeRequest>(value).is_err(),
            "invalid value was accepted"
        );
    }

    for value in [
        json!({ "source": { "text": "Text", "id": "" }, "products": ["html"] }),
        json!({ "source": { "text": "Text" }, "products": ["diagnostics"], "policy": { "maxDiagnostics": 1001 } }),
        json!({ "source": { "text": "Text" }, "products": ["html"], "policy": { "allowedSchemes": ["https", "HTTPS"] } }),
    ] {
        let request = serde_json::from_value(value).expect("structurally valid request");
        assert_eq!(
            analyze_request(request, &NeverCancel)
                .expect_err("invalid request")
                .code,
            "invalid-request"
        );
    }
}

#[test]
fn render_input_defaults_are_omission_only_except_bibliography_reset() {
    let base = json!({
        "source": { "text": "Text" },
        "products": ["html"]
    });
    let valid_resources = [
        json!({
            "references": [{
                "sourceStart": 0,
                "sourceEnd": 1,
                "outcome": { "status": "resolved", "href": "https://example.test" }
            }]
        }),
        json!({
            "assets": [{
                "sourceStart": 0,
                "sourceEnd": 1,
                "outcome": {
                    "status": "resolved",
                    "href": "https://example.test/a",
                    "mediaType": "text/plain",
                    "byteLength": 42
                }
            }]
        }),
        json!({
            "citations": [{
                "sourceStart": 0,
                "sourceEnd": 1,
                "outcome": { "status": "resolved" }
            }],
            "bibliography": { "title": "References" }
        }),
        json!({ "bibliography": null }),
    ];
    for resources in valid_resources {
        let mut request = base.clone();
        request["resources"] = resources;
        serde_json::from_value::<AnalyzeRequest>(request).expect("valid omitted field");
    }

    let invalid_resources = [
        json!({ "references": [{ "sourceStart": 0, "sourceEnd": 1, "outcome": { "status": "resolved", "href": "https://example.test", "displayText": null } }] }),
        json!({ "references": [{ "sourceStart": 0, "sourceEnd": 1, "outcome": { "status": "resolved", "href": "https://example.test", "notices": null } }] }),
        json!({ "assets": [{ "sourceStart": 0, "sourceEnd": 1, "outcome": { "status": "resolved", "href": "https://example.test/a", "mediaType": "text/plain", "byteLength": null } }] }),
        json!({ "citations": [{ "sourceStart": 0, "sourceEnd": 1, "outcome": { "status": "resolved", "segments": null } }] }),
        json!({ "citations": [{ "sourceStart": 0, "sourceEnd": 1, "outcome": { "status": "resolved", "segments": [{ "text": "citation", "anchor": null }] } }] }),
        json!({ "bibliography": { "title": "References", "entries": null } }),
        json!({ "bibliography": { "title": "References", "entries": [{ "citationKey": "key", "text": "entry", "label": null }] } }),
        json!({ "bibliography": { "title": "References", "entries": [{ "citationKey": "key", "text": "entry", "number": null }] } }),
    ];
    for resources in invalid_resources {
        let mut request = base.clone();
        request["resources"] = resources;
        assert!(
            serde_json::from_value::<AnalyzeRequest>(request).is_err(),
            "present null was accepted"
        );
    }
}

#[test]
fn attribute_maps_accept_only_string_and_null_values() {
    let request: AnalyzeRequest = serde_json::from_value(json!({
        "source": {
            "text": ":locked: changed\n",
            "attributes": { "set": "value", "unset": null }
        },
        "products": ["diagnostics"],
        "policy": { "protectedAttributes": { "locked": null, "set": "value" } }
    }))
    .expect("string and null attribute values");
    let serialized = serde_json::to_value(&request).expect("serialize attribute maps");
    assert_eq!(serialized["source"]["attributes"]["set"], "value");
    assert!(serialized["source"]["attributes"]["unset"].is_null());
    assert!(serialized["policy"]["protectedAttributes"]["locked"].is_null());
    assert_eq!(
        serde_json::from_value::<AnalyzeRequest>(serialized.clone()).expect("round-trip request"),
        request
    );

    let response = analyze(serialized).expect("diagnostics response");
    assert!(
        response["diagnostics"]
            .as_array()
            .is_some_and(|diagnostics| {
                diagnostics.iter().any(|diagnostic| {
                    diagnostic["code"] == "protected-attribute"
                        && diagnostic["severity"] == "warning"
                })
            })
    );
}

#[test]
fn response_contains_only_requested_products() {
    let response = analyze(json!({
        "source": { "text": "= Title\n\nText" },
        "products": ["html", "symbols", "document"]
    }))
    .expect("response");
    let object = response.as_object().expect("object response");
    assert_eq!(
        object
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>(),
        ["document", "html", "symbols"].into_iter().collect()
    );
    assert!(
        response["html"]
            .as_str()
            .is_some_and(|html| html.contains("<h1"))
    );
    assert_eq!(response["symbols"][0]["name"], "Title");
    assert!(response["document"].is_object());
}

#[test]
fn host_url_checks_follow_product_selection_and_the_combined_diagnostic_limit() {
    let run = |products: &[&str], limit| {
        analyze(json!({
            "source": { "text": "link:https://example.org[example]" },
            "products": products,
            "settings": { "html": { "documentMode": "fragment" } },
            "policy": {
                "authoredUrls": { "allowedSchemes": [] },
                "activeUrls": { "allowedSchemes": [] },
                "maxDiagnostics": limit
            }
        }))
        .expect("valid request")
    };
    let analysis = run(&["diagnostics"], 1000);
    assert!(analysis.get("html").is_none());
    assert_eq!(analysis["diagnostics"].as_array().unwrap().len(), 1);

    let both = ["diagnostics", "html"];
    let rendered = run(&both, 1000);
    assert_eq!(rendered["html"], "<p>example</p>\n");
    let warnings = rendered["diagnostics"].as_array().unwrap();
    assert_eq!(warnings.len(), 2);
    assert_eq!(warnings[0]["code"], "invalid-url-scheme");
    assert_eq!(warnings[1]["code"], "invalid-url-scheme");
    assert_ne!(warnings[0]["message"], warnings[1]["message"]);
    assert_eq!(
        run(&both, 0),
        json!({"html": rendered["html"], "diagnostics":[]})
    );
}

#[test]
fn html_preserves_analysis_rules_for_local_references() {
    let source = json!({ "text": "<<bad>> と xref:#bad[here]\n" });
    for options in [
        json!({}),
        json!({ "settings": { "lint": { "rules": { "unresolved-cross-reference": { "enabled": false } } } } }),
        json!({ "settings": { "lint": { "rules": { "unresolved-cross-reference": { "severity": "error" } } } } }),
        json!({ "policy": { "maxDiagnostics": 1 } }),
        json!({ "policy": { "maxDiagnostics": 0 } }),
    ] {
        let run = |products: Value| {
            let mut request = options.clone();
            request["source"] = source.clone();
            request["products"] = products;
            analyze(request).expect("valid request")
        };
        let lint = run(json!(["diagnostics"]));
        let both = run(json!(["diagnostics", "html"]));
        assert_eq!(both["diagnostics"], lint["diagnostics"], "{options}");
        assert_eq!(both["html"], "<p>bad とhere</p>\n");
    }
}

#[test]
fn malformed_references_keep_the_analysis_diagnostic() {
    let source = json!({ "text": "xref:#[here]" });
    let lint = analyze(json!({ "source": source, "products": ["diagnostics"] })).expect("analysis");
    let both = analyze(json!({ "source": source, "products": ["diagnostics", "html"] }))
        .expect("analysis and HTML");
    assert_eq!(both["diagnostics"], lint["diagnostics"]);
    assert_eq!(both["diagnostics"][0]["code"], "invalid-cross-reference");
}

#[test]
fn html_keeps_host_resolution_notices_and_limits_the_combined_result() {
    let run = |limit| {
        analyze(json!({
            "source": { "text": "xref:guide.adoc#missing[other] <<local>>\n" },
            "products": ["html", "diagnostics"],
            "settings": { "lint": {
                "rules": { "unresolved-cross-reference": { "severity": "error" } }
            } },
            "policy": { "maxDiagnostics": limit },
        }))
        .expect("valid request")
    };
    let both = run(10);
    let diagnostics = both["diagnostics"].as_array().expect("diagnostics");
    assert_eq!(diagnostics.len(), 2);
    assert_eq!(diagnostics[0]["code"], "unresolved-cross-reference");
    assert_eq!(diagnostics[0]["range"]["start"], 5);
    assert_eq!(diagnostics[0]["severity"], "warning");
    assert_eq!(diagnostics[1]["severity"], "error");
    assert_eq!(run(1)["diagnostics"], json!([diagnostics[0]]));
    assert_eq!(run(0)["diagnostics"], json!([]));
}

#[test]
fn render_only_references_survive_even_when_local_lint_is_disabled() {
    let response = analyze(json!({
        "source": { "text": "<<bad>> and footnote:[<<no>>]." },
        "products": ["html", "diagnostics"],
        "settings": { "lint": { "rules": { "unresolved-cross-reference": { "enabled": false } } } }
    }))
    .expect("analysis and HTML");
    let diagnostics = response["diagnostics"].as_array().expect("diagnostics");
    // The footnote body is checked only when it is rendered.
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["range"], json!({ "start": 24, "end": 26 }));
    assert_eq!(diagnostics[0]["code"], "unresolved-cross-reference");
}

#[test]
fn resources_expand_includes_and_supply_render_inputs() {
    let response = analyze(json!({
        "source": { "text": "include::chapter.adoc[]", "id": "main.adoc" },
        "products": ["html", "syntax"],
        "resources": { "documents": { "chapter.adoc": "== Included\n" } },
        "policy": { "includes": "expand" }
    }))
    .expect("response");
    assert!(
        response["html"]
            .as_str()
            .is_some_and(|html| html.contains("Included"))
    );
}

#[test]
fn native_json_entry_uses_the_common_error_shape() {
    let error = analyze_json(r#"{"source":{"text":"Text"},"products":{"html":false}}"#)
        .expect_err("invalid request");
    let error: AdocWeaveError = serde_json::from_str(&error).expect("error JSON");
    assert_eq!(error.code, "invalid-request");
    assert!(!error.message.is_empty());
}

#[test]
fn cancellation_uses_the_common_error_code() {
    let request = serde_json::from_value(json!({
        "source": { "text": "Text" },
        "products": ["html"]
    }))
    .expect("request");
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    assert_eq!(
        analyze_request(request, &cancellation)
            .expect_err("cancelled")
            .code,
        "cancelled"
    );
}

#[test]
fn byte_ranges_use_utf8_encoded_offsets() {
    let response = analyze(json!({
        "source": { "text": "= 文書\n" },
        "products": ["symbols"]
    }))
    .expect("response");
    assert_eq!(response["symbols"][0]["range"]["end"], 9);
}

#[test]
fn title_visibility_is_independent_from_document_mode_and_structure() {
    let source = "= 記録\nSome Author\nv1.0, 2026-01-01\n\n本文です。\n";
    for mode in ["fragment", "complete"] {
        let response = analyze(json!({
            "source": { "text": source },
            "products": ["html", "document"],
            "settings": { "html": { "documentMode": mode } },
            "policy": { "renderDocumentTitle": false }
        }))
        .expect("embedded page");
        let html = response["html"].as_str().unwrap();
        if mode == "fragment" {
            assert_eq!(html, "<p>本文です。</p>\n");
        } else {
            assert!(html.contains("<title>記録</title>"));
            assert!(html.contains("<body>\n<p>本文です。</p>\n</body>"));
        }
        assert_eq!(response["document"]["title"]["text"], "記録");
        assert_eq!(
            response["document"]["structure"]["headings"][0]["kind"],
            "document-title"
        );
    }
}

#[test]
fn heading_display_titles_share_ids_with_the_toc_without_rendering_html() {
    let source = "= Log\n:book: Book\n\n[#intro]\n== {book} *review* `1` link:https://example.org[Link]\n\n[discrete]\n== _Aside_\n";
    let response = analyze(json!({
        "source": { "text": source }, "products": ["document"]
    }))
    .expect("structure");
    assert!(response.get("html").is_none());
    let structure = &response["document"]["structure"];
    let first = &structure["headings"][1];
    assert_eq!(first["displayTitle"], "Book review 1 Link");
    assert_eq!(
        first["title"],
        "{book} *review* `1` link:https://example.org[Link]"
    );
    assert_eq!(first["id"], "intro");
    assert_eq!(first["id"], structure["toc"][0]["id"]);
    assert_eq!(structure["headings"][2]["displayTitle"], "Aside");
    assert_eq!(structure["headings"][2]["tocIncluded"], false);
}

#[test]
fn attribute_snapshots_use_the_expanded_header_and_preserve_queries() {
    let response = analyze(json!({
        "source": {
            "text": "= 記録\n:category: diary\ninclude::meta.adoc[]\n\n== 本文\n\n:category: review\n:line!:\n",
            "id": "main.adoc",
            "attributes": { "base": "articles", "hidden": null }
        },
        "resources": {
            "documents": { "meta.adoc": ":base: ignored\n:hidden: ignored\n:path: {base}/2025\n:line: soft \\\n  break\n:invalid: {unknown}\n" }
        },
        "products": ["headerAttributes", "finalAttributes", "attributeQueries"]
    })).expect("attribute snapshots");
    assert_eq!(
        response["headerAttributes"],
        json!([
            ["base", "articles"],
            ["category", "diary"],
            ["line", "soft break"],
            ["path", "articles/2025"]
        ])
    );
    assert_eq!(
        response["finalAttributes"],
        json!([
            ["base", "articles"],
            ["category", "review"],
            ["path", "articles/2025"]
        ])
    );
    let bindings = response["attributeQueries"]["bindings"].as_array().unwrap();
    assert!(
        bindings
            .iter()
            .any(|binding| binding["error"] == "undefined")
    );
    assert_eq!(
        bindings
            .iter()
            .filter(|binding| binding["occurrence"]["name"] == "category")
            .count(),
        2
    );
}

#[test]
fn no_header_still_exposes_external_attributes_on_request() {
    let response = analyze(json!({
        "source": { "text": "Body\n\n:late: value\n", "attributes": { "base": "articles" } },
        "products": ["headerAttributes"]
    }))
    .expect("header only");
    assert_eq!(
        response,
        json!({ "headerAttributes": [["base", "articles"]] })
    );
}

#[test]
fn parsed_settings_are_sparse_and_do_not_copy_project_data() {
    let text = r#"{
        "schemaVersion": 3,
        "settings": { "html": { "roles": ["memo"], "renderUiMacros": false } },
        "project": { "attributes": { "private": { "value": "secret" } }, "stylesheetFiles": ["private.css"] }
    }"#;
    let parsed = parse_config(text).expect("valid configuration");
    assert_eq!(
        serde_json::to_value(parsed).unwrap(),
        json!({
            "settings": { "html": { "roles": ["memo"], "renderUiMacros": false } },
            "projectOnly": ["project.attributes", "project.stylesheetFiles"]
        })
    );
    let empty = parse_config(r#"{"schemaVersion":3}"#).unwrap();
    assert_eq!(
        serde_json::to_value(empty).unwrap(),
        json!({"settings": {}, "projectOnly":[]})
    );
}

#[test]
fn config_failures_are_separate_from_analysis_and_never_echo_values() {
    for input in [
        r#"{"schemaVersion":2}"#,
        r#"{"schemaVersion":3, "schemaVersion":3}"#,
        r#"{"schemaVersion":3, "project":{"attributes":{"token":{"value":"secret","unset":true}}}}"#,
        r#"{"schemaVersion":3, "settings":{"html":{"roles":[".secret"]}}}"#,
        r#"{"schemaVersion":3, "settings":{"lint":{"rules":{"macro-boundary":{},"macro-boundary":{}}}}}"#,
    ] {
        let error = parse_config(input).expect_err("invalid config");
        assert_eq!(error.code, "invalid-config");
        assert!(!error.message.contains("secret"));
    }
    assert_eq!(
        parse_config(&" ".repeat(adocweave_settings::MAX_CONFIG_BYTES + 1))
            .unwrap_err()
            .code,
        "input-limit-exceeded"
    );
}

#[test]
fn settings_are_checked_even_if_overridden_or_the_product_is_not_requested() {
    let input = json!({
        "source": { "text": "Text" },
        "products": ["diagnostics"],
        "settings": { "html": { "roles": ["memo", ".bad"] } },
        "overrides": { "html": { "roles": [] } }
    });
    let error = analyze(input).unwrap_err();
    assert_eq!(error.code, "invalid-request");
    assert!(
        error.message.contains("settings.html.roles[1]"),
        "{error:?}"
    );
}

#[test]
fn sparse_overrides_only_affect_the_current_document_and_selected_products() {
    let config = parse_config(
        r#"{
        "schemaVersion": 3,
        "settings": {
            "lint": {"rules":{"macro-boundary":{"severity":"error"}}},
            "html": {"roles":["memo"], "renderUiMacros":true}
        }
    }"#,
    )
    .unwrap();
    let mut request = json!({
        "source": { "text": "[.memo]\n説明です。footnote:[例] kbd:[Alt]\n" },
        "settings": config.settings,
        "products": ["diagnostics"]
    });
    let original = analyze(request.clone()).unwrap();
    assert_eq!(original, json!({"diagnostics":[]}));
    request["products"] = json!(["html", "diagnostics"]);
    let mut overridden = request.clone();
    overridden["overrides"] = json!({
        "lint":{"rules":{"macro-boundary":{"enabled":true}}},
        "html":{"roles":[], "renderUiMacros":false}
    });
    let changed = analyze(overridden).unwrap();
    assert_eq!(changed["diagnostics"][0]["code"], "macro-boundary");
    assert_eq!(changed["diagnostics"][0]["severity"], "error");
    let html = changed["html"].as_str().unwrap();
    assert!(
        !html.contains("role-memo") && !html.contains("<kbd"),
        "{html}"
    );
    let unchanged = analyze(request).unwrap();
    let html = unchanged["html"].as_str().unwrap();
    assert!(
        html.contains("role-memo") && html.contains("<kbd"),
        "{html}"
    );
    assert_eq!(unchanged["diagnostics"], json!([]));
}

#[test]
fn invalid_requests_identify_the_bad_field_without_echoing_its_value() {
    let base = json!({"source":{"text":"text"}, "products":["document"]});
    for (field, value, path) in [
        (
            "products",
            json!({"html":{"stylesheets":[{"kind":"inline","css":"secret"}]}}),
            "products",
        ),
        (
            "settings",
            json!({"html":{"renderUiMacros":"secret"}}),
            "settings.html.renderUiMacros",
        ),
        (
            "overrides",
            json!({"html":{"roles":[".secret"]}}),
            "overrides.html.roles[0]",
        ),
        (
            "overrides",
            json!({"syntaxMode":"secret"}),
            "overrides.syntaxMode",
        ),
    ] {
        let mut request = base.clone();
        request[field] = value;
        let message = analyze_json(&request.to_string()).expect_err("invalid request");
        assert!(message.contains(path), "{message}");
        assert!(!message.contains("secret"), "{message}");
    }
    assert!(analyze_json(&format!("{base}{{}}")).is_err());
}
