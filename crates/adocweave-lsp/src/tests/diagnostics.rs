use super::*;

#[test]
fn diagnostics_use_current_version_codes_and_unicode_positions() {
    let text = "日😀e\u{301} ";
    for (encoding, expected_start, expected_end) in [
        (PositionEncoding::Utf8, 10, 11),
        (PositionEncoding::Utf16, 5, 6),
    ] {
        let project = TestProject::new();
        let mut service = Session::default();
        service.position_encoding = encoding;
        let document = project.open(&mut service, "unicode.adoc", 3, text);
        let diagnostics = service.diagnostics(&document).expect("diagnostics");
        assert_eq!(diagnostics.version, Some(3));
        assert_eq!(
            diagnostics.diagnostics[0].code,
            Some(lsp::NumberOrString::String(
                "trailing-whitespace".to_owned()
            ))
        );
        assert_eq!(
            diagnostics.diagnostics[0].range.start.character,
            expected_start
        );
        assert_eq!(diagnostics.diagnostics[0].range.end.character, expected_end);
    }
}

#[test]
fn macro_spacing_keeps_the_authored_diagnostic_position() {
    let line = "日本語 pass:[x]と stem:[y]です。";
    let source = format!("日本語\r\n{line} \r\n");
    for (encoding, end) in [
        (PositionEncoding::Utf8, line.len()),
        (PositionEncoding::Utf16, line.encode_utf16().count()),
    ] {
        let project = TestProject::new();
        let mut service = Session::default();
        service.position_encoding = encoding;
        let uri = project.open(&mut service, "spacing.adoc", 1, &source);
        let diagnostics = service.diagnostics(&uri).expect("diagnostics");
        let trailing = diagnostics
            .diagnostics
            .iter()
            .find(|diagnostic| {
                diagnostic.code
                    == Some(lsp::NumberOrString::String(
                        "trailing-whitespace".to_owned(),
                    ))
            })
            .expect("trailing whitespace");
        let column = u32::try_from(end).unwrap();
        assert_eq!(trailing.range.start, lsp::Position::new(1, column));
        assert_eq!(trailing.range.end, lsp::Position::new(1, column + 1));
    }
}

#[test]
fn link_and_xref_diagnostics_share_ranges_and_quick_fixes() {
    let project = TestProject::new();
    let mut service = Session::default();
    initialize(&mut service, &["utf-16"]);
    let document = project.open(
        &mut service,
        "references.adoc",
        2,
        "日😀 link:guide.adoc[Guide]\nxref:data.json[Data]\n",
    );

    let diagnostics = service.diagnostics(&document).expect("diagnostics");
    assert_eq!(diagnostics.version, Some(2));
    assert_eq!(
        diagnostics.diagnostics.len(),
        2,
        "{:#?}",
        diagnostics.diagnostics
    );
    assert_eq!(
        diagnostics.diagnostics[0].code,
        Some(lsp::NumberOrString::String("asciidoc-file-link".to_owned()))
    );
    assert_eq!(
        diagnostics.diagnostics[0].severity,
        Some(lsp::DiagnosticSeverity::WARNING)
    );
    assert_eq!(
        diagnostics.diagnostics[0].range,
        lsp::Range::new(lsp::Position::new(0, 4), lsp::Position::new(0, 8))
    );
    assert_eq!(
        diagnostics.diagnostics[1].code,
        Some(lsp::NumberOrString::String("non-asciidoc-xref".to_owned()))
    );
    assert_eq!(
        diagnostics.diagnostics[1].range,
        lsp::Range::new(lsp::Position::new(1, 0), lsp::Position::new(1, 4))
    );

    let actions = serde_json::to_value(
        all_code_actions(&service, &document)
            .expect("actions")
            .expect("response"),
    )
    .expect("serialize");
    let replacements = actions
        .as_array()
        .expect("actions")
        .iter()
        .filter_map(|action| action["edit"]["documentChanges"][0]["edits"][0]["newText"].as_str())
        .collect::<Vec<_>>();
    assert!(replacements.contains(&"xref"));
    assert!(replacements.contains(&"link"));
}

#[test]
fn opt_in_macro_boundary_diagnostic_uses_lsp_positions() {
    let project = TestProject::new();
    let mut service = Session::default();
    service.position_encoding = PositionEncoding::Utf16;
    service
        .update_configuration(json!({"enabledRules": ["macro-boundary"]}))
        .expect("configuration");
    let document = project.document("macro-boundary.adoc", "日😀xref:guide.adoc[Guide]\n");
    let mut jobs = service.begin_open(typed(json!({
        "textDocument": {
            "uri": document,
            "languageId": "asciidoc",
            "version": 4,
            "text": "日😀xref:guide.adoc[Guide]\n"
        }
    })));
    let job = jobs.pop().expect("analysis job");
    adopt(&mut service, job);

    let diagnostics = service.diagnostics(&document).expect("diagnostics");
    let boundary = diagnostics
        .diagnostics
        .iter()
        .find(|diagnostic| {
            diagnostic.code == Some(lsp::NumberOrString::String("macro-boundary".to_owned()))
        })
        .expect("macro-boundary diagnostic");
    assert_eq!(boundary.severity, Some(lsp::DiagnosticSeverity::WARNING));
    assert_eq!(
        boundary.range,
        lsp::Range::new(lsp::Position::new(0, 3), lsp::Position::new(0, 7))
    );
}

#[test]
fn diagnostics_preserve_invalid_explicit_ordered_number_ranges() {
    let project = TestProject::new();
    let mut service = Session::default();
    let document = project.open(
        &mut service,
        "ordered-list.adoc",
        1,
        "4294967296. overflow\n0. zero\n",
    );
    let diagnostics = service.diagnostics(&document).expect("diagnostics");

    assert_eq!(diagnostics.diagnostics.len(), 2);
    assert!(diagnostics.diagnostics.iter().all(|diagnostic| {
        diagnostic.code
            == Some(lsp::NumberOrString::String(
                "invalid-list-presentation".to_owned(),
            ))
            && diagnostic.range.start.line <= 1
    }));
}

#[test]
fn diagnostics_preserve_invalid_table_presentation_ranges() {
    let project = TestProject::new();
    let mut service = Session::default();
    let document = project.open(
        &mut service,
        "table.adoc",
        1,
        "[frame=ends,frame=sides,grid=diagonal,width=75%,options=autowidth]\n|===\n|cell\n|===\n",
    );
    let diagnostics = service.diagnostics(&document).expect("diagnostics");

    assert_eq!(diagnostics.diagnostics.len(), 3);
    assert!(diagnostics.diagnostics.iter().all(|diagnostic| {
        diagnostic.code == Some(lsp::NumberOrString::String("invalid-table".to_owned()))
            && diagnostic.range.start.line == 0
    }));
}

#[test]
fn close_clears_diagnostics() {
    let project = TestProject::new();
    let mut service = Session::default();
    let document_uri = project.open(&mut service, "a.adoc", 1, "bad ");
    assert!(service.close(&document_uri).closed);
    let diagnostics = service.diagnostics(&document_uri).expect("clear");
    assert!(diagnostics.diagnostics.is_empty());
    assert_eq!(diagnostics.version, None);
}
