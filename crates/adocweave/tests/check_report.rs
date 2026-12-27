//! A report combines included, cross-document and filesystem diagnostics once.
use serde_json::Value;
use std::fs;
use std::process::Command;

#[test]
fn mixed_sources_share_the_same_locations_and_counts_in_all_formats() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    fs::write(root.join("a.adoc"), "include::part.adoc[]\r\n").unwrap();
    fs::write(root.join("part.adoc"), "本文😀 xref:b.adoc#消失[参照]\r\n").unwrap();
    fs::write(root.join("b.adoc"), "image::lost.png[画像]\n").unwrap();
    let render = |format| {
        let report = Command::new(env!("CARGO_BIN_EXE_adocweave"))
            .current_dir(root)
            .args([
                "check",
                "--no-config",
                "--color",
                "never",
                "--format",
                format,
                "--summary",
                "--project-root",
                ".",
                "--check-xref-anchors",
                "a.adoc",
                "b.adoc",
            ])
            .output()
            .unwrap();
        assert_eq!(report.status.code(), Some(1), "{report:?}");
        let summary = String::from_utf8(report.stderr).unwrap();
        assert_eq!(
            summary.trim(),
            "adocweave check: errors=1, warnings=1, information=0, hints=0"
        );
        String::from_utf8(report.stdout).unwrap()
    };
    let human = render("human");
    let github = render("github");
    let records: Vec<Value> = serde_json::from_str(&render("json")).unwrap();
    let sarif: Value = serde_json::from_str(&render("sarif")).unwrap();
    let runs = sarif["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    let results = runs[0]["results"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(results.len(), records.len());
    assert_eq!(human.lines().count(), records.len());
    assert_eq!(github.lines().count(), records.len());
    for (index, (source, code, column)) in [
        (
            "include:part.adoc",
            "missing-reference-anchor",
            "本文😀 xref:b.adoc#".len() + 1,
        ),
        ("b.adoc", "local-target-missing", 8),
    ]
    .into_iter()
    .enumerate()
    {
        let record = &records[index];
        assert_eq!(record["sourceId"], source);
        assert_eq!(record["code"], code);
        assert_eq!(record["range"]["start"], column - 1);
        let result = &results[index];
        assert_eq!(result["ruleId"], code);
        let location = &result["locations"][0]["physicalLocation"];
        assert_eq!(location["artifactLocation"]["uri"], source);
        assert_eq!(location["region"]["startColumn"], column);
        assert!(human.contains(&format!("{source}:1:{column}:")), "{human}");
        assert!(
            github.contains(&format!("col={column},title={code}::")),
            "{github}"
        );
    }
    assert_eq!(records[1]["target"], "lost.png");
    assert_eq!(records[1]["line"], 1);
    assert_eq!(records[1]["column"], 8);
    assert!(human.contains("(target: lost.png)"));
}

#[test]
fn related_locations_and_edits_identify_their_original_files() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let main = "[#duplicate]\n== First\n\ninclude::part.adoc[]\n";
    fs::write(root.join("a.adoc"), main).unwrap();
    fs::write(
        root.join("part.adoc"),
        "[#duplicate]\n== Second\n\nText.  \n",
    )
    .unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_adocweave"))
        .current_dir(root)
        .args(["check", "--no-config", "--format", "json", "a.adoc"])
        .output()
        .unwrap();
    let records: Vec<Value> = serde_json::from_slice(&result.stdout).unwrap();
    let duplicate = records
        .iter()
        .find(|row| row["code"] == "duplicate-anchor")
        .unwrap_or_else(|| panic!("{records:?}"));
    assert_eq!(duplicate["sourceId"], "include:part.adoc");
    assert_eq!(duplicate["related"][0]["sourceId"], "a.adoc");
    let fix = records
        .iter()
        .find_map(|row| row["fixes"].get(0))
        .unwrap_or_else(|| panic!("{records:?}"));
    assert_eq!(fix["applicable"], true);
    assert_eq!(fix["edits"][0]["sourceId"], "include:part.adoc");
}
