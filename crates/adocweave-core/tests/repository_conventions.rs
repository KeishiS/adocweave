//! Check tracked manuscripts, crate dependencies and isolation from host APIs.

use std::collections::BTreeSet;
use std::fs;
use std::process::Command;

use adocweave_core::{AnalysisOptions, Engine};

fn repository_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn collect_rust_files(directory: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
    if !directory.exists() {
        return;
    }
    for entry in fs::read_dir(directory).expect("Rust module directory") {
        let path = entry.expect("Rust module entry").path();
        if path.is_dir() {
            collect_rust_files(&path, files);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            files.push(path);
        }
    }
}

fn analyze(path: &str) -> adocweave_core::Analysis {
    let source = fs::read_to_string(repository_root().join(path))
        .unwrap_or_else(|error| panic!("{path}: {error}"));
    Engine::new(AnalysisOptions::default())
        .analyze(&source)
        .unwrap_or_else(|error| panic!("{path}: {error}"))
}

#[test]
fn tracked_adoc_corpus_is_lossless_and_has_valid_ranges() {
    let output = Command::new("git")
        .args(["ls-files", "-z", "*.adoc"])
        .current_dir(repository_root())
        .output()
        .expect("git ls-files");
    assert!(output.status.success());
    for path in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|path| !path.is_empty())
    {
        let path = std::str::from_utf8(path).expect("UTF-8 repository path");
        let analysis = analyze(path);
        assert_eq!(analysis.syntax().reconstruct(), analysis.source(), "{path}");
        for diagnostic in analysis.diagnostics() {
            let range = diagnostic.range;
            assert!(range.start() <= range.end(), "{path}: {range:?}");
            assert!(
                range.end().to_usize() <= analysis.source().len(),
                "{path}: {range:?}"
            );
            assert!(
                analysis.source().is_char_boundary(range.start().to_usize()),
                "{path}"
            );
            assert!(
                analysis.source().is_char_boundary(range.end().to_usize()),
                "{path}"
            );
        }
    }
}

#[test]
fn normative_documents_have_no_diagnostics() {
    for path in [
        "docs/README.adoc",
        "fixtures/lint/description-list.adoc",
        "fixtures/terminal/contract.adoc",
        "fixtures/lint/metadata-attribute.adoc",
    ] {
        let analysis = analyze(path);
        let diagnostics = analysis.diagnostics();
        assert!(diagnostics.is_empty(), "{path}: {diagnostics:?}");
    }
}

#[test]
fn malformed_documents_report_the_expected_diagnostics_in_order() {
    let cases: &[(&str, &[&str])] = &[
        (
            "fixtures/grammar/ambiguous.adoc",
            &["monospace-boundary", "unclosed-inline", "unclosed-block"],
        ),
        (
            "fixtures/references/incomplete-note.adoc",
            &["invalid-cross-reference", "invalid-cross-reference"],
        ),
        (
            "fixtures/security/adversarial.adoc",
            &[
                "invalid-url-scheme",
                "invalid-url-scheme",
                "invalid-url-scheme",
                "inconsistent-list",
            ],
        ),
    ];
    for &(path, expected) in cases {
        let analysis = analyze(path);
        let actual: Vec<_> = analysis
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.code.as_str())
            .collect();
        assert_eq!(actual, expected, "{path}");
    }
}

fn workspace_dependencies(manifest: &str) -> BTreeSet<&str> {
    manifest
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name.trim()))
        .filter(|name| name.starts_with("adocweave"))
        .collect()
}

#[test]
fn workspace_crates_have_the_final_dependency_direction() {
    let root = repository_root();
    let core =
        fs::read_to_string(root.join("crates/adocweave-core/Cargo.toml")).expect("core manifest");
    let cli = fs::read_to_string(root.join("crates/adocweave/Cargo.toml")).expect("CLI manifest");
    let lsp =
        fs::read_to_string(root.join("crates/adocweave-lsp/Cargo.toml")).expect("LSP manifest");
    let project = fs::read_to_string(root.join("crates/adocweave-project/Cargo.toml"))
        .expect("project manifest");
    let settings = fs::read_to_string(root.join("crates/adocweave-settings/Cargo.toml"))
        .expect("settings manifest");
    let wasm = fs::read_to_string(root.join("crates/adocweave-wasm/Cargo.toml"))
        .expect("WebAssembly manifest");
    let textlint = fs::read_to_string(root.join("crates/adocweave-textlint/Cargo.toml"))
        .expect("textlint manifest");

    assert_eq!(workspace_dependencies(&core), BTreeSet::new());
    assert_eq!(
        workspace_dependencies(&settings),
        BTreeSet::from(["adocweave-core"])
    );
    assert_eq!(
        workspace_dependencies(&cli),
        BTreeSet::from(["adocweave-core", "adocweave-lsp", "adocweave-project"])
    );
    assert_eq!(
        workspace_dependencies(&lsp),
        BTreeSet::from(["adocweave-core", "adocweave-project"])
    );
    assert_eq!(
        workspace_dependencies(&project),
        BTreeSet::from(["adocweave-core", "adocweave-settings"])
    );
    assert_eq!(
        workspace_dependencies(&wasm),
        BTreeSet::from(["adocweave-core", "adocweave-settings"])
    );
    assert_eq!(
        workspace_dependencies(&textlint),
        BTreeSet::from(["adocweave-core"])
    );
}

#[test]
fn core_and_settings_do_not_access_the_environment() {
    let mut files = Vec::new();
    for package in ["adocweave-core", "adocweave-settings"] {
        let source_root = repository_root().join("crates").join(package).join("src");
        collect_rust_files(&source_root, &mut files);
    }
    for path in files {
        let source = fs::read_to_string(&path).expect("core source");
        for forbidden in [
            "std::env",
            "std::fs",
            "std::net",
            "std::process",
            "async_lsp",
            "js_sys",
            "tokio",
            "wasm_bindgen",
            "web_sys",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} accesses an environment dependency through {forbidden}",
                path.display()
            );
        }
    }
}
