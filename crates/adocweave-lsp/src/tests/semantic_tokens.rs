use super::*;

fn token_data(service: &Session, document: &lsp::Url) -> Value {
    let tokens = service
        .semantic_tokens(document)
        .expect("semantic tokens")
        .expect("full semantic tokens");
    serde_json::to_value(tokens).expect("serialize")["data"].take()
}

#[test]
fn semantic_tokens_are_sorted_deduplicated_and_delta_encoded() {
    let project = TestProject::new();
    let mut service = Session::default();
    open_reference_workspace(&mut service, &project);
    assert_eq!(
        token_data(&service, &project.uri("a.adoc")),
        json!([
            0, 2, 6, 1, 0, // [[target]]
            3, 6, 6, 0, 0, // <<target>>
            0, 18, 12, 0, 0, // xref:b.adoc#other
            1, 0, 19, 0, 0, // https://example.com
        ])
    );
}

#[test]
fn missing_snapshot_has_an_empty_semantic_token_response() {
    let project = TestProject::new();
    let mut service = Session::default();
    initialize(&mut service, &["utf-16"]);
    assert_eq!(
        token_data(&service, &project.uri("not-open.adoc")),
        json!([])
    );
}

#[test]
fn semantic_tokens_split_multiline_inline_ranges_at_crlf_boundaries() {
    for (encoding, first_length) in [("utf-8", 5), ("utf-16", 3)] {
        let project = TestProject::new();
        let mut service = Session::default();
        initialize(&mut service, &[encoding]);
        let document_uri = project.open(&mut service, "multiline.adoc", 1, "``a😀\r\nb``");

        assert_eq!(
            token_data(&service, &document_uri),
            json!([0, 2, first_length, 0, 0, 1, 0, 1, 0, 0])
        );
    }
}

#[test]
fn semantic_tokens_leave_syntactic_headings_to_editor_grammars() {
    let project = TestProject::new();
    let mut service = Session::default();
    initialize(&mut service, &["utf-8"]);
    let document_uri = project.open(
        &mut service,
        "heading.adoc",
        1,
        "= Document\n\n== Section\n",
    );

    assert_eq!(token_data(&service, &document_uri), json!([]));
}

#[test]
fn external_link_tokens_keep_exact_ranges_even_when_document_links_reject_the_url() {
    let source = "😀 https://example.com/path[Safe]\n\
javascript:alert(1)[Unsafe]\n\
https://example.com:99999[Invalid port]\n";
    for (encoding, expected_start) in [("utf-8", 5), ("utf-16", 3)] {
        let project = TestProject::new();
        let mut service = Session::default();
        initialize(&mut service, &[encoding]);
        let document = project.open(&mut service, "external-link-tokens.adoc", 1, source);

        assert_eq!(
            token_data(&service, &document),
            json!([0, expected_start, 24, 0, 0, 1, 0, 19, 0, 0, 1, 0, 25, 0, 0]),
            "{encoding}"
        );
    }
}
