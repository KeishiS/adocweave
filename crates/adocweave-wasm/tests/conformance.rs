use adocweave_core::{AnalysisOptions, Engine, NeverCancel};
use adocweave_wasm::{AnalyzeRequest, analyze_request};
use serde_json::json;

#[test]
fn syntax_contains_the_native_tree_and_utf8_token_ranges() {
    let source = "あ";
    let native = Engine::new(AnalysisOptions::default())
        .analyze(source)
        .expect("native analysis");
    let request: AnalyzeRequest = serde_json::from_value(json!({
        "source": { "text": source },
        "products": { "syntax": true }
    }))
    .expect("request");
    let boundary = analyze_request(request, &NeverCancel).expect("boundary analysis");
    let expected = format!("{}Tokens\n  Text@0..3\n", native.syntax().snapshot());

    assert_eq!(boundary.syntax.as_deref(), Some(expected.as_str()));
}

#[test]
fn native_and_wasm_boundary_produce_the_same_html() {
    let source = "= Title\n\nText *strong*.\n";
    let native = Engine::new(AnalysisOptions::default())
        .analyze(source)
        .expect("native analysis");
    let expected = adocweave_core::output::html::render(
        native.document(),
        &adocweave_core::output::html::RenderPolicy::default(),
    )
    .html;
    let request: AnalyzeRequest = serde_json::from_value(json!({
        "source": { "text": source },
        "products": { "html": true }
    }))
    .expect("request");
    let boundary = analyze_request(request, &NeverCancel).expect("boundary analysis");

    assert_eq!(boundary.html.as_deref(), Some(expected.as_str()));
}
