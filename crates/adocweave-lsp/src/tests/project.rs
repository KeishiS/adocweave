//! Project observation and workspace-authority integration tests.

use std::fs;

use super::*;

fn initialize_root(session: &mut Session, root: &std::path::Path) {
    let root = lsp::Url::from_directory_path(root).expect("workspace URI");
    initialize_with_params(
        session,
        typed(json!({
            "processId": null,
            "rootUri": root,
            "capabilities": {}
        })),
    );
}

fn workspace_folder(name: &str, path: &std::path::Path) -> serde_json::Value {
    json!({
        "name": name,
        "uri": lsp::Url::from_file_path(path).expect("workspace URI")
    })
}

#[test]
fn unrelated_watched_file_does_not_reanalyze_an_open_document() {
    let project = TestProject::new();
    let root = project.root();
    let document = root.join("guide.adoc");
    fs::write(&document, "= Guide\n").expect("document");
    let document_uri = lsp::Url::from_file_path(&document).expect("document URI");
    let unrelated_uri =
        lsp::Url::from_file_path(root.join("unrelated.txt")).expect("unrelated URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(&mut session, document_uri.as_str(), 1, "= Guide\n");

    let jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": unrelated_uri, "type": 1}]
    })));

    assert!(jobs.is_empty());
}

#[test]
fn include_change_reanalyzes_only_the_observing_document() {
    let project = TestProject::new();
    let root = project.root();
    let include = root.join("part.txt");
    let first = root.join("first.adoc");
    let second = root.join("second.adoc");
    fs::write(&include, "old\n").expect("include");
    fs::write(&first, "include::part.txt[]\n").expect("first document");
    fs::write(&second, "= Second\n").expect("second document");
    let include_uri = lsp::Url::from_file_path(&include).expect("include URI");
    let first_uri = lsp::Url::from_file_path(&first).expect("first URI");
    let second_uri = lsp::Url::from_file_path(&second).expect("second URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(&mut session, first_uri.as_str(), 1, "include::part.txt[]\n");
    open(&mut session, second_uri.as_str(), 1, "= Second\n");
    fs::write(&include, "new\n").expect("changed include");

    let jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": include_uri, "type": 2}]
    })));

    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].uri, first_uri.as_str());
}

#[test]
fn missing_include_creation_reanalyzes_the_document() {
    let project = TestProject::new();
    let root = project.root();
    let document = root.join("guide.adoc");
    let include = root.join("missing.txt");
    fs::write(&document, "include::missing.txt[]\n").expect("document");
    let document_uri = lsp::Url::from_file_path(&document).expect("document URI");
    let include_uri = lsp::Url::from_file_path(&include).expect("include URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(
        &mut session,
        document_uri.as_str(),
        1,
        "include::missing.txt[]\n",
    );
    fs::write(&include, "created\n").expect("created include");

    let jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": include_uri, "type": 1}]
    })));

    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].uri, document_uri.as_str());
}

#[test]
fn watched_config_creation_edits_recovery_and_removal_reanalyze_the_document() {
    let project = TestProject::new();
    let mut session = Session::default();
    initialize_root(&mut session, project.root());
    let source = include_str!("../../../../fixtures/config/portable/manual.adoc");
    let settings = include_str!("../../../../fixtures/config/portable/.adocweave.json");
    let document = project.open(&mut session, "manual.adoc", 1, source);
    let config = project.path(".adocweave.json");
    let diagnostics = |session: &Session| session.diagnostics(&document).unwrap().diagnostics;
    let reload = |session: &mut Session, event: u32| {
        let jobs = session.handle_workspace_files_changed(typed(json!({
            "changes": [{"uri": project.uri(".adocweave.json"), "type": event}]
        })));
        assert_eq!(jobs.len(), 1);
        for job in jobs {
            adopt(session, job);
        }
        diagnostics(session)
    };
    assert!(diagnostics(&session).is_empty());
    fs::write(&config, settings).unwrap();
    let report = reload(&mut session, 1);
    assert_eq!(report.len(), 1);
    assert_eq!(
        report[0].code,
        Some(lsp::NumberOrString::String("macro-boundary".into()))
    );
    assert_eq!(report[0].severity, Some(lsp::DiagnosticSeverity::ERROR));
    assert_eq!(
        report[0].range,
        lsp::Range::new(lsp::Position::new(7, 5), lsp::Position::new(7, 13))
    );

    let corrected = source.replace("。footnote:", "。 footnote:");
    change(
        &mut session,
        document.as_str(),
        2,
        json!([{"text": corrected}]),
    )
    .unwrap();
    assert!(diagnostics(&session).is_empty());
    change(
        &mut session,
        document.as_str(),
        3,
        json!([{"text": source}]),
    )
    .unwrap();
    assert_eq!(diagnostics(&session), report);

    fs::write(&config, r#"{"schemaVersion":3,"settings":false}"#).unwrap();
    let invalid = reload(&mut session, 2);
    assert_eq!(invalid.len(), 1);
    assert_eq!(
        invalid[0].code,
        Some(lsp::NumberOrString::String("project-config-error".into()))
    );
    fs::write(&config, settings).unwrap();
    assert_eq!(reload(&mut session, 2), report);
    fs::remove_file(&config).unwrap();
    assert!(reload(&mut session, 3).is_empty());
}

#[test]
fn editor_rule_override_inherits_the_severity_from_the_project() {
    let project = TestProject::new();
    project.document(
        ".adocweave.json",
        r#"{
        "schemaVersion": 3,
        "settings": {"lint": {"rules": {"macro-boundary": {"severity": "error"}}}}
    }"#,
    );
    let mut session = Session::default();
    initialize_root(&mut session, project.root());
    let document = project.open(&mut session, "guide.adoc", 1, "説明です。footnote:[例]\n");
    assert!(
        session
            .diagnostics(&document)
            .unwrap()
            .diagnostics
            .is_empty()
    );
    for job in session
        .update_configuration(json!({"enabledRules":["macro-boundary"]}))
        .unwrap()
    {
        adopt(&mut session, job);
    }
    let report = session.diagnostics(&document).unwrap();
    assert_eq!(report.diagnostics.len(), 1);
    assert_eq!(
        report.diagnostics[0].severity,
        Some(lsp::DiagnosticSeverity::ERROR)
    );
}

#[test]
fn innermost_folder_and_file_folder_select_the_expected_authority() {
    let project = TestProject::new();
    let root = project.root();
    let nested = root.join("nested");
    let sibling = root.join("sibling");
    fs::create_dir(&nested).expect("nested folder");
    fs::create_dir(&sibling).expect("sibling folder");
    let document = nested.join("guide.adoc");
    fs::write(root.join("outer.txt"), "outer\n").expect("outer resource");
    fs::write(sibling.join("secret.txt"), "secret\n").expect("sibling resource");
    let source = "include::../outer.txt[]\ninclude::../sibling/secret.txt[]\n";
    fs::write(&document, source).expect("document");
    let document_uri = lsp::Url::from_file_path(&document).expect("document URI");

    let mut nested_session = Session::default();
    initialize_with_params(
        &mut nested_session,
        typed(json!({
            "processId": null,
            "capabilities": {"workspace": {"workspaceFolders": true}},
            "workspaceFolders": [
                workspace_folder("root", root),
                workspace_folder("nested", &nested),
                workspace_folder("sibling", &sibling)
            ]
        })),
    );
    let nested_job = nested_session
        .begin_open(typed(json!({
            "textDocument": {
                "uri": document_uri,
                "languageId": "asciidoc",
                "version": 1,
                "text": source
            }
        })))
        .pop()
        .expect("nested analysis");
    assert_eq!(
        nested_job
            .prepared_request
            .as_ref()
            .expect("prepared request")
            .request
            .authority
            .project_root(),
        nested
    );
    let completed = process_project_snapshot(nested_job);
    let crate::service::ProjectAnalysisOutcome::Processed(Ok(result)) = completed.outcome else {
        panic!("project processing result");
    };
    let resources = result.targets[0]
        .resources
        .iter()
        .filter(|resource| resource.kind == adocweave_project::ProjectResourceKind::Include)
        .collect::<Vec<_>>();
    assert_eq!(resources.len(), 1);
    assert!(
        resources.iter().all(|resource| {
            matches!(
                resource.outcome,
                adocweave_project::ProjectResourceOutcome::Failed(
                    adocweave_project::ProjectResourceFailure::Rejected(ref error)
                ) if error.code == adocweave_project::ProjectResourceErrorCode::OutsideAuthority
            )
        }),
        "{resources:#?}"
    );

    let sibling_job = nested_session
        .begin_change(typed(json!({
            "textDocument": {"uri": document_uri, "version": 2},
            "contentChanges": [{"text": "include::../sibling/secret.txt[]\n"}]
        })))
        .expect("sibling request")
        .pop()
        .expect("sibling analysis");
    let sibling_completed = process_project_snapshot(sibling_job);
    let crate::service::ProjectAnalysisOutcome::Processed(Ok(sibling_result)) =
        sibling_completed.outcome
    else {
        panic!("sibling project processing result");
    };
    assert!(sibling_result.targets[0].resources.iter().any(|resource| {
        matches!(
            resource.outcome,
            adocweave_project::ProjectResourceOutcome::Failed(
                adocweave_project::ProjectResourceFailure::Rejected(ref error)
            ) if resource.kind == adocweave_project::ProjectResourceKind::Include
                && error.code == adocweave_project::ProjectResourceErrorCode::OutsideAuthority
        )
    }));

    let mut file_session = Session::default();
    initialize_with_params(
        &mut file_session,
        typed(json!({
            "processId": null,
            "capabilities": {"workspace": {"workspaceFolders": true}},
            "workspaceFolders": [workspace_folder("guide", &document)]
        })),
    );
    let file_job = file_session
        .begin_open(typed(json!({
            "textDocument": {
                "uri": document_uri,
                "languageId": "asciidoc",
                "version": 1,
                "text": source
            }
        })))
        .pop()
        .expect("file analysis");
    assert_eq!(
        file_job
            .prepared_request
            .as_ref()
            .expect("prepared request")
            .request
            .authority
            .project_root(),
        nested
    );
}

#[test]
fn config_and_local_target_changes_reanalyze_only_the_observing_document() {
    let project = TestProject::new();
    let root = project.root();
    let config = root.join(".adocweave.json");
    let target = root.join("target.adoc");
    let first = root.join("first.adoc");
    let second = root.join("second.adoc");
    fs::write(
        &config,
        r#"{"schemaVersion":3,"project":{"localTargets":{"enabled":true,"projectRoot":"."}}}"#,
    )
    .expect("config");
    fs::write(&target, "= Target\n").expect("target");
    fs::write(&first, "xref:target.adoc[Target]\n").expect("first document");
    fs::write(&second, "= Second\n").expect("second document");
    let config_uri = lsp::Url::from_file_path(&config).expect("config URI");
    let target_uri = lsp::Url::from_file_path(&target).expect("target URI");
    let first_uri = lsp::Url::from_file_path(&first).expect("first URI");
    let second_uri = lsp::Url::from_file_path(&second).expect("second URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(
        &mut session,
        first_uri.as_str(),
        1,
        "xref:target.adoc[Target]\n",
    );
    open(&mut session, second_uri.as_str(), 1, "= Second\n");

    let target_jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": target_uri, "type": 2}]
    })));
    assert_eq!(target_jobs.len(), 1);
    assert_eq!(target_jobs[0].uri, first_uri.as_str());
    adopt(
        &mut session,
        target_jobs.into_iter().next().expect("target job"),
    );

    let config_jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": config_uri, "type": 2}]
    })));
    assert_eq!(config_jobs.len(), 2);
    assert_eq!(
        config_jobs
            .iter()
            .map(|job| job.uri.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([first_uri.as_str(), second_uri.as_str()])
    );
}

#[test]
fn closing_one_root_removes_only_its_observations() {
    let project = TestProject::new();
    let root = project.root();
    let include = root.join("shared.txt");
    let first = root.join("first.adoc");
    let second = root.join("second.adoc");
    fs::write(&include, "shared\n").expect("include");
    fs::write(&first, "include::shared.txt[]\n").expect("first document");
    fs::write(&second, "include::shared.txt[]\n").expect("second document");
    let include_uri = lsp::Url::from_file_path(&include).expect("include URI");
    let first_uri = lsp::Url::from_file_path(&first).expect("first URI");
    let second_uri = lsp::Url::from_file_path(&second).expect("second URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(
        &mut session,
        first_uri.as_str(),
        1,
        "include::shared.txt[]\n",
    );
    open(
        &mut session,
        second_uri.as_str(),
        1,
        "include::shared.txt[]\n",
    );

    assert!(session.close(&first_uri).closed);
    let jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": include_uri, "type": 2}]
    })));
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].uri, second_uri.as_str());
}

#[test]
fn watch_overflow_reanalyzes_each_open_document_once() {
    let project = TestProject::new();
    let root = project.root();
    let first_uri = lsp::Url::from_file_path(root.join("first.adoc")).expect("first URI");
    let second_uri = lsp::Url::from_file_path(root.join("second.adoc")).expect("second URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(&mut session, first_uri.as_str(), 1, "= First\n");
    open(&mut session, second_uri.as_str(), 1, "= Second\n");
    let changes = (0..=crate::service::MAX_WORKSPACE_WATCH_CHANGES)
        .map(|index| {
            json!({
                "uri": lsp::Url::from_file_path(root.join(format!("changed-{index}.txt")))
                    .expect("changed URI"),
                "type": 2
            })
        })
        .collect::<Vec<_>>();

    let jobs = session.handle_workspace_files_changed(typed(json!({"changes": changes})));

    assert_eq!(jobs.len(), 2);
    assert_eq!(
        jobs.iter()
            .map(|job| job.uri.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        std::collections::BTreeSet::from([first_uri.as_str(), second_uri.as_str()])
    );
}

#[test]
fn repeated_watch_events_count_toward_the_overflow_limit() {
    let project = TestProject::new();
    let root = project.root();
    let document_uri = lsp::Url::from_file_path(root.join("guide.adoc")).expect("document URI");
    let repeated_uri = lsp::Url::from_file_path(root.join("unrelated.txt")).expect("repeated URI");
    let mut session = Session::default();
    initialize_root(&mut session, root);
    open(&mut session, document_uri.as_str(), 1, "= Guide\n");
    let changes = (0..=crate::service::MAX_WORKSPACE_WATCH_CHANGES)
        .map(|_| json!({"uri": repeated_uri, "type": 2}))
        .collect::<Vec<_>>();

    let jobs = session.handle_workspace_files_changed(typed(json!({"changes": changes})));

    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].uri, document_uri.as_str());
}

#[test]
fn slide_diagnostics_follow_author_selection_and_unsaved_include_changes() {
    let project = TestProject::new();
    let mut session = Session::default();
    initialize(&mut session, &["utf-16"]);
    let bad = "[.columns]\n--\n[.column]\n---\nA\n---\n--\n";
    let part = project.open(&mut session, "part.adoc", 1, bad);
    let root = project.open(
        &mut session,
        "talk.adoc",
        1,
        "= T\n\n== Page\n\ninclude::part.adoc[]\n\ninclude::part.adoc[]\n",
    );
    assert!(session.diagnostics(&part).unwrap().diagnostics.is_empty());
    let declared = "= T\n:adocweave-target: revealjs\n\n== Page\n\ninclude::part.adoc[]\n\ninclude::part.adoc[]\n";
    change(&mut session, root.as_str(), 2, json!([{"text":declared}])).unwrap();
    let report = session.diagnostics(&part).unwrap();
    assert_eq!(report.version, Some(1));
    assert_eq!(report.diagnostics.len(), 2, "{report:?}");
    for (diagnostic, (line, code)) in report.diagnostics.iter().zip([
        (1, "slides-misplaced-columns"),
        (3, "slides-misplaced-column"),
    ]) {
        assert_eq!(diagnostic.range.start, lsp::Position::new(line, 0));
        assert_eq!(
            diagnostic.code,
            Some(lsp::NumberOrString::String(code.to_owned()))
        );
        assert_eq!(diagnostic.severity, Some(lsp::DiagnosticSeverity::ERROR));
    }
    // The primary analysis can still report the ordinary include directives.
    assert!(session.diagnostics(&root).unwrap().diagnostics.iter().all(|d| {
        !matches!(&d.code, Some(lsp::NumberOrString::String(code)) if code.starts_with("slides-"))
    }));
    change(
        &mut session,
        part.as_str(),
        2,
        json!([{"text":"Corrected.\n"}]),
    )
    .unwrap();
    assert!(session.diagnostics(&part).unwrap().diagnostics.is_empty());
    assert_eq!(fs::read_to_string(project.path("part.adoc")).unwrap(), bad);
}

#[test]
fn slide_diagnostics_refresh_when_header_attribute_resolution_changes() {
    let project = TestProject::new();
    let mut session = Session::default();
    initialize_root(&mut session, project.root());
    let config = project.document(
        ".adocweave.json",
        r#"{"schemaVersion":3,"project":{"attributes":{"output":{"value":"revealjs"}}}}"#,
    );
    let root = project.open(
        &mut session,
        "talk.adoc",
        1,
        "= T\n:adocweave-target: {output}\n:slides-aspect-ratio: invalid\n\n== Page\n",
    );
    let report = session.diagnostics(&root).unwrap();
    assert_eq!(report.diagnostics.len(), 1, "{report:?}");
    assert_eq!(
        report.diagnostics[0].code,
        Some(lsp::NumberOrString::String(
            "slides-invalid-aspect-ratio".to_owned()
        ))
    );
    assert_eq!(report.diagnostics[0].range.start, lsp::Position::new(2, 0));
    project.document(
        ".adocweave.json",
        r#"{"schemaVersion":3,"project":{"attributes":{"output":{"value":"html"}}}}"#,
    );
    let jobs = session.handle_workspace_files_changed(typed(json!({
        "changes": [{"uri": config, "type": 2}]
    })));
    assert_eq!(jobs.len(), 1);
    for job in jobs {
        adopt(&mut session, job);
    }
    assert!(session.diagnostics(&root).unwrap().diagnostics.is_empty());
}
