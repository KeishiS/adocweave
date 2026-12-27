use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn run(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_adocweave"))
        .current_dir(root)
        .args(args)
        .output()
        .expect("adocweave")
}

fn check(root: &Path, args: &[&str], code: i32) -> String {
    let mut command = vec!["check", "--check-xref-anchors", "--project-root", "."];
    command.extend_from_slice(args);
    let output = run(root, &command);
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn checking_is_explicit_and_uses_both_inputs_in_either_order() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(root.join("docs/other.adoc"), "= B\n\n[#present]\n== 例\n").unwrap();
    let source = "= A\n\nxref:docs/other.adoc#missing[参照]\n";
    fs::write(root.join("README.adoc"), source).unwrap();
    let default = run(
        root,
        &["check", "--project-root", ".", "README.adoc", "docs"],
    );
    assert!(default.status.success() && default.stdout.is_empty());
    let no_root = run(root, &["check", "--check-xref-anchors", "README.adoc"]);
    assert_eq!(no_root.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&no_root.stderr).contains("--project-root"));

    let warning = check(root, &["README.adoc", "docs"], 0);
    assert!(
        warning.starts_with("README.adoc:3:22: warning[missing-reference-anchor]:"),
        "{warning}"
    );
    assert!(warning.contains("docs/other.adoc#missing"));
    assert_eq!(
        check(root, &["--fail-on", "warning", "docs", "README.adoc"], 1),
        warning
    );
    fs::write(
        root.join("README.adoc"),
        source.replace("missing", "present"),
    )
    .unwrap();
    assert!(check(root, &["--fail-on", "warning", "README.adoc", "docs"], 0).is_empty());
}

#[test]
fn ids_match_expanded_html_and_are_checked_per_occurrence() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("other.adoc"), "= B\n\ninclude::part.adoc[]\n").unwrap();
    fs::write(
        root.join("part.adoc"),
        "[#明示]\n== 例\n\n== 同名\n\n== 同名\n",
    )
    .unwrap();
    let html = run(root, &["convert", "other.adoc"]);
    assert!(html.status.success());
    let html = String::from_utf8(html.stdout).unwrap();
    for id in ["明示", "_同名", "_同名_2"] {
        assert!(html.contains(&format!("id=\"{id}\"")), "{html}");
    }
    fs::write(
        root.join("source.adoc"),
        concat!(
            "xref:other.adoc#明示[] xref:other.adoc#_同名[] xref:other.adoc#_同名_2[]\n",
            "xref:other.adoc#不明[] xref:other.adoc#不明[]\n",
        ),
    )
    .unwrap();
    let result = check(root, &["--format", "json", "other.adoc", "source.adoc"], 0);
    let items: Vec<Value> = serde_json::from_str(&result).unwrap();
    let items: Vec<_> = items
        .iter()
        .filter(|item| item["code"] == "missing-reference-anchor")
        .collect();
    assert_eq!(items.len(), 2, "{result}");
    assert_ne!(items[0]["range"], items[1]["range"]);
    for item in items {
        assert_eq!(item["severity"], "warning");
        assert!(
            item["message"]
                .as_str()
                .unwrap()
                .contains("other.adoc#不明")
        );
    }
}

#[test]
fn an_unselected_file_is_not_read_and_missing_files_keep_the_existing_error() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("other.adoc"), [0xff]).unwrap();
    fs::write(root.join("source.adoc"), "xref:other.adoc#missing[]\n").unwrap();
    let info = check(root, &["--fail-on", "warning", "source.adoc"], 0);
    assert!(
        info.contains("information[unchecked-reference-anchor]"),
        "{info}"
    );
    assert!(info.contains("not selected"));
    fs::write(root.join("source.adoc"), "xref:absent.adoc#missing[]\n").unwrap();
    let error = check(root, &["source.adoc"], 1);
    assert!(error.contains("error[local-target-missing]"));
    assert_eq!(error.lines().count(), 1);
}

#[test]
fn required_include_failures_leave_the_anchor_unchecked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("source.adoc"), "xref:other.adoc#x[]\n").unwrap();
    fs::write(root.join("other.adoc"), "include::missing.adoc[]\n").unwrap();
    let report = check(root, &["source.adoc", "other.adoc"], 1);
    assert!(report.contains("local-target-missing"), "{report}");
    assert!(report.contains("unchecked-reference-anchor"), "{report}");
    assert!(report.contains("incomplete"), "{report}");
    assert!(!report.contains("missing-reference-anchor"), "{report}");

    fs::write(root.join("other.adoc"), "include::missing.adoc[optional]\n").unwrap();
    let report = check(root, &["source.adoc", "other.adoc"], 0);
    assert!(
        report.contains("warning[missing-reference-anchor]"),
        "{report}"
    );
}

#[test]
fn checks_only_asciidoc_xrefs_within_the_project_root() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("docs")).unwrap();
    fs::write(root.join("outside.adoc"), "= Outside\n").unwrap();
    fs::write(root.join("docs/page.html"), "<h1>Title</h1>\n").unwrap();
    fs::write(root.join("docs/guide.adoc"), "= Guide\n").unwrap();
    fs::write(
        root.join("docs/source.adoc"),
        concat!(
            "xref:../outside.adoc#missing[]\n",
            "xref:guide%20book.asciidoc#invalid[]\n",
            "xref:guide.adoc[] xref:page.html#missing[] link:guide.adoc#missing[]\n",
            "xref:https://example.com/remote.adoc#missing[] <<local>>\n",
        ),
    )
    .unwrap();
    let output = run(
        root,
        &[
            "check",
            "--check-xref-anchors",
            "--project-root",
            "docs",
            "docs",
            "outside.adoc",
        ],
    );
    assert_eq!(output.status.code(), Some(1));
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("local-target-outside-root"), "{report}");
    assert!(report.contains("local-target-unverifiable"), "{report}");
    assert!(report.contains("unresolved-cross-reference"), "{report}");
    assert!(!report.contains("reference-anchor"), "{report}");
}

#[test]
fn matches_checked_paths_and_counts_warnings_and_unchecked_anchors_separately() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("guide.asciidoc"), "[#intro]\n== Intro\n").unwrap();
    fs::write(root.join("omitted.adoc"), "= Omitted\n").unwrap();
    fs::write(
        root.join("source.adoc"),
        concat!(
            "xref:./guide.asciidoc#intro[] xref:guide.asciidoc#gone[]\n",
            "xref:omitted.adoc#skip[]\n"
        ),
    )
    .unwrap();
    let output = run(
        root,
        &[
            "check",
            "--check-xref-anchors",
            "--project-root",
            ".",
            "--summary",
            "--fail-on",
            "never",
            "source.adoc",
            "guide.asciidoc",
        ],
    );
    assert!(output.status.success(), "{output:?}");
    let summary = String::from_utf8(output.stderr).unwrap();
    assert!(
        summary.contains("errors=0, warnings=1, information=1"),
        "{summary}"
    );
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(report.contains("guide.asciidoc#gone"), "{report}");
    assert!(!report.contains("#intro"));
}

#[cfg(target_os = "linux")]
#[test]
fn symlinks_resolve_the_document_without_changing_the_authored_extension() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("other.adoc"), "[#intro]\n== Intro\n").unwrap();
    for name in ["alias.adoc", "alias.html"] {
        std::os::unix::fs::symlink("other.adoc", root.join(name)).unwrap();
    }
    fs::write(
        root.join("source.adoc"),
        "xref:alias.adoc#intro[] xref:alias.adoc#gone[] xref:alias.html#gone[]\n",
    )
    .unwrap();
    let report = check(root, &["source.adoc", "other.adoc"], 0);
    assert_eq!(
        report.matches("missing-reference-anchor").count(),
        1,
        "{report}"
    );
    assert!(report.contains("alias.adoc#gone"), "{report}");
    assert!(!report.contains("unchecked-reference-anchor"), "{report}");
}

#[test]
fn expanded_references_report_the_authored_target_range() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = "= A\n:dest: other.adoc#gone\n\nxref:{dest}[]\n";
    fs::write(root.join("source.adoc"), source).unwrap();
    fs::write(root.join("other.adoc"), "= B\n").unwrap();
    let result = check(root, &["--format", "json", "source.adoc", "other.adoc"], 0);
    let issues: Vec<Value> = serde_json::from_str(&result).unwrap();
    let start = source.find("{dest}").unwrap();
    assert_eq!(issues.len(), 1, "{result}");
    assert_eq!(issues[0]["range"]["start"], start);
    assert_eq!(issues[0]["range"]["end"], start + "{dest}".len());
    assert!(result.contains("other.adoc#gone"), "{result}");
}

#[test]
fn repeated_includes_report_the_original_anchor_once_in_all_formats() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("parts")).unwrap();
    let source = "本文 xref:../other.adoc#消失[]\n";
    let start = source.find("消失").unwrap();
    fs::write(root.join("parts/link.adoc"), source).unwrap();
    fs::write(root.join("other.adoc"), "= B\n").unwrap();
    fs::write(
        root.join("root.adoc"),
        "include::parts/link.adoc[]\n\ninclude::parts/link.adoc[]\n",
    )
    .unwrap();
    let render = |format| check(root, &["--format", format, "root.adoc", "other.adoc"], 0);
    let human = render("human");
    assert_eq!(human.lines().count(), 1, "{human}");
    assert!(
        human.starts_with(&format!("include:parts/link.adoc:1:{}: warning", start + 1)),
        "{human}"
    );
    let github = render("github");
    assert!(github.starts_with(&format!("::warning file=include%3Aparts/link.adoc,line=1,col={},title=missing-reference-anchor::", start + 1)), "{github}");
    let diagnostics: Vec<Value> = serde_json::from_str(&render("json")).unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["sourceId"], "include:parts/link.adoc");
    assert_eq!(diagnostics[0]["range"]["start"], start);
    assert_eq!(diagnostics[0]["range"]["end"], start + "消失".len());
    let sarif: Value = serde_json::from_str(&render("sarif")).unwrap();
    let result = &sarif["runs"][0]["results"][0];
    assert_eq!(result["ruleId"], "missing-reference-anchor");
    assert_eq!(result["level"], "warning");
    let location = &result["locations"][0]["physicalLocation"];
    assert_eq!(
        location["artifactLocation"]["uri"],
        "include:parts/link.adoc"
    );
    assert_eq!(location["region"]["startColumn"], start + 1);
}
