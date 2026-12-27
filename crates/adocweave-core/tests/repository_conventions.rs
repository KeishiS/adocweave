//! Check tracked manuscripts, crate dependencies and isolation from host APIs.

use std::fs;
use std::process::Command;

use adocweave_core::{AnalysisOptions, Engine};

fn repository_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn collect_rust_files(directory: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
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

#[test]
fn workspace_dependencies_respect_the_host_boundary() {
    // Use package names resolved by Cargo, including renamed and optional dependencies.
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--format-version=1",
            "--locked",
            "--offline",
        ])
        .current_dir(repository_root())
        .output()
        .expect("cargo metadata");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("Cargo metadata");
    let packages = metadata["packages"].as_array().expect("workspace packages");
    for package in packages {
        let name = package["name"].as_str().expect("package name");
        let allowed: &[&str] = match name {
            "adocweave-core" => &[],
            "adocweave-settings" | "adocweave-textlint" => &["adocweave-core"],
            "adocweave-project" | "adocweave-wasm" => &["adocweave-core", "adocweave-settings"],
            "adocweave-lsp" => &["adocweave-core", "adocweave-project"],
            "adocweave" => &["adocweave-core", "adocweave-project", "adocweave-lsp"],
            _ => continue,
        };
        for dependency in package["dependencies"].as_array().expect("dependencies") {
            let target = dependency["name"].as_str().expect("dependency name");
            if packages.iter().any(|p| p["name"] == target) {
                assert!(
                    allowed.contains(&target),
                    "{name} must not depend on {target}"
                );
            }
        }
    }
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
