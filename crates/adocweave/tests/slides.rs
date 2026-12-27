use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn convert(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_adocweave"))
        .current_dir(root)
        .arg("convert")
        .args(arguments)
        .output()
        .expect("adocweave command")
}

fn success(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write(root: &Path, path: &str, content: &str) {
    fs::write(root.join(path), content).unwrap();
}

const SVG: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\"><rect width=\"80\" height=\"80\" fill=\"#123\"/><text x=\"2\" y=\"20\">結果</text></svg>";

#[test]
fn block_titles_preserve_slide_scopes_fragments_and_footnote_targets() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        include_str!("../../../fixtures/slides/block-titles.adoc"),
    );
    for audience in ["public", "presenter"] {
        success(&convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--audience",
                audience,
                "--output",
                audience,
            ],
        ));
        let html = fs::read_to_string(root.path().join(audience).join("index.html")).unwrap();
        assert_block_titles(&html);
        assert_eq!(html.contains("PRIVATE_NOTE_TITLE"), audience == "presenter");
        assert_eq!(html.contains("PRIVATE_NOTE_BODY"), audience == "presenter");
        for private in ["PRIVATE_NOTE_BLOCK_TITLE", "PRIVATE_NOTE_BLOCK_FOOTNOTE"] {
            assert_eq!(html.contains(private), audience == "presenter");
        }
        assert_eq!(
            html.matches("class=\"footnote-ref\"").count(),
            if audience == "presenter" { 3 } else { 2 },
        );
    }
    let single = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--single-file",
        ],
    );
    success(&single);
    let html = String::from_utf8(single.stdout).unwrap();
    assert_block_titles(&html);
    assert!(!html.contains("PRIVATE_NOTE"));
    assert_eq!(html.matches("class=\"footnote-ref\"").count(), 2);
}

fn assert_block_titles(html: &str) {
    for title in [
        "Paragraph <strong>title</strong>",
        "Definition title",
        "List title",
        "Quote title",
        "Left title",
        "Right title",
        "Code <strong>title</strong>",
        "Verse title",
        "Inner <strong>title</strong>",
    ] {
        assert_eq!(html.matches(title).count(), 1, "{title}: {html}");
    }
    assert_eq!(html.matches("id=\"paragraph\"").count(), 1);
    assert_eq!(html.matches("id=\"bare-container\"").count(), 1);
    assert!(html.contains("<li class=\"fragment\" data-fragment-index=\"0\">"));
    assert!(html.contains("<div class=\"title\">List title</div>"));
    assert!(!html.contains("PRIVATE_COMMENT"));
    assert!(!html.contains("PRIVATE_VERSE_COMMENT"));
    check_fragment_targets(html);
}

#[test]
fn comment_titles_do_not_create_slide_inputs_or_change_body_counters() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        concat!(
            "= Talk\n\n== Slide\n\n",
            ".PRIVATE footnote:[SECRET] cite:[p] latexmath:[x] <<missing>> {counter:count}\n",
            "////\nPRIVATE_BODY\n////\n\nCounter {counter:count}.\n",
        ),
    );
    for audience in ["public", "presenter"] {
        let output = convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--audience",
                audience,
                "--output",
                audience,
                "--slides-helper",
                "missing-helper",
            ],
        );
        success(&output);
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        assert!(!diagnostics.contains("warning["), "{diagnostics}");
        assert!(!diagnostics.contains("error["), "{diagnostics}");
        let html = fs::read_to_string(root.path().join(audience).join("index.html")).unwrap();
        assert!(html.contains("Counter 1."), "{html}");
        assert!(!html.contains("PRIVATE"));
        assert!(!html.contains("SECRET"));
        assert!(!html.contains("class=\"footnote-ref\""));
    }
}

#[test]
fn single_file_writes_public_html_to_stdout_without_a_helper_or_side_files() {
    let root = tempfile::tempdir().unwrap();
    let source = "= Talk\n\n== Slide\n\nPUBLIC BODY\n\n[.notes]\n--\nPRIVATE NOTES latexmath:[secret] cite:[private].\n\nimage::hidden.svg[private]\n--\n";
    write(root.path(), "talk.adoc", source);
    let options = [
        "--no-config",
        "talk.adoc",
        "--to",
        "revealjs",
        "--single-file",
        "--slides-helper",
        "missing-helper",
    ];
    let output = convert(root.path(), &options);
    success(&output);
    let mut explicit_options = options.to_vec();
    explicit_options.extend(["--audience", "public"]);
    let explicit = convert(root.path(), &explicit_options);
    success(&explicit);
    assert!(
        output.stdout == explicit.stdout,
        "single-file output must default to the public audience"
    );
    let html = String::from_utf8(output.stdout).unwrap();
    assert!(html.to_ascii_lowercase().starts_with("<!doctype html>"));
    assert!(html.contains("PUBLIC BODY"));
    assert!(!html.contains("PRIVATE NOTES"));
    assert!(!html.contains("hidden.svg"));
    assert!(!html.contains("src=\"assets/"));
    assert!(!html.contains("href=\"assets/"));
    assert_eq!(
        fs::read_to_string(root.path().join("talk.adoc")).unwrap(),
        source
    );
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn single_file_failure_keeps_stdout_empty() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nimage::missing.png[]\n",
    );
    let output = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--single-file",
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
}

#[test]
fn single_file_invalid_options_fail_before_reading_input() {
    let root = tempfile::tempdir().unwrap();
    for options in [
        &["convert", "missing.adoc", "--single-file"][..],
        &["convert", "missing.adoc", "--to", "revealjs"],
        &[
            "convert",
            "missing.adoc",
            "--to",
            "revealjs",
            "--single-file",
            "--output",
            "dist",
        ],
        &[
            "convert",
            "missing.adoc",
            "--to",
            "revealjs",
            "--single-file",
            "--audience",
            "presenter",
        ],
        &[
            "preview",
            "missing.adoc",
            "--to",
            "revealjs",
            "--single-file",
        ],
        &["serve", "missing", "--single-file"],
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_adocweave"))
            .current_dir(root.path())
            .args(options)
            .output()
            .expect("invalid single-file options");
        assert_eq!(output.status.code(), Some(2), "{options:?}");
        assert!(output.stdout.is_empty(), "{options:?}");
    }
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn slide_aspect_ratio_defaults_to_auto() {
    for header in [
        "",
        ":slides-aspect-ratio: auto\n",
        ":slides-aspect-ratio: 16:9\n:slides-aspect-ratio!:\n",
    ] {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "talk.adoc",
            &format!("= Talk\n{header}\n== Slide\n\nBody.\n"),
        );
        success(&convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
            ],
        ));
        let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
        assert!(!html.contains("data-aspect-ratio="), "{html}");
    }
}

#[test]
fn slide_aspect_ratio_accepts_fixed_and_referenced_header_values() {
    for (header, expected) in [
        (":slides-aspect-ratio: 16:9\n", "16:9"),
        (":slides-aspect-ratio: 16:10\n", "8:5"),
        (":slides-aspect-ratio: 4:3\n", "4:3"),
        (":ratio: 1920:1080\n:slides-aspect-ratio: {ratio}\n", "16:9"),
        (":slides-aspect-ratio: 1:4\n", "1:4"),
        (":slides-aspect-ratio: 4:1\n", "4:1"),
    ] {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "talk.adoc",
            &format!("= Talk\n{header}\n== Slide\n\nBody.\n"),
        );
        success(&convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
            ],
        ));
        let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
        assert!(
            html.contains(&format!("data-aspect-ratio=\"{expected}\"")),
            "{html}"
        );
    }
}

#[test]
fn misplaced_slide_aspect_ratio_has_original_source_and_preserves_output() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "talk.adoc", "= Talk\n\n== Slide\n\nBody.\n");
    let arguments = [
        "--no-config",
        "talk.adoc",
        "--to",
        "revealjs",
        "--output",
        "dist",
    ];
    success(&convert(root.path(), &arguments));
    let files = ["index.html", ".adocweave-manifest.json"]
        .map(|file| (file, fs::read(root.path().join("dist").join(file)).unwrap()));
    for attribute in [
        ":slides-aspect-ratio: 4:3",
        ":slides-aspect-ratio: invalid",
        ":slides-aspect-ratio!:",
    ] {
        for (source, location) in [
            (format!("= Talk\n\n{attribute}\n\n== Slide\n\nBody.\n"), "talk.adoc:3:"),
            ("= Talk\n:slides-aspect-ratio: 16:9\n\n== Slide\n\ninclude::settings.adoc[]\n\nBody.\n".to_owned(), "settings.adoc:1:"),
        ] {
            write(root.path(), "talk.adoc", &source);
            write(root.path(), "settings.adoc", &format!("{attribute}\n"));
            let output = convert(root.path(), &arguments);
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(!output.status.success(), "{stderr}");
            assert!(stderr.contains("error[slides-misplaced-aspect-ratio]"), "{stderr}");
            assert!(stderr.contains(location), "{stderr}");
            for (file, original) in &files {
                assert_eq!(fs::read(root.path().join("dist").join(file)).unwrap(), *original);
            }
        }
    }
}

#[test]
fn configured_slide_aspect_ratio_overrides_header_values_and_unsetting() {
    for (configuration, header, expected) in [
        (
            serde_json::json!({"value":"4:3"}),
            ":slides-aspect-ratio: 16:9\n",
            Some("4:3"),
        ),
        (
            serde_json::json!({"value":"16:10"}),
            ":slides-aspect-ratio!:\n",
            Some("8:5"),
        ),
        (
            serde_json::json!({"value":"auto"}),
            ":slides-aspect-ratio: 16:9\n",
            None,
        ),
        (
            serde_json::json!({"unset":true}),
            ":slides-aspect-ratio: 16:9\n",
            None,
        ),
    ] {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            ".adocweave.json",
            &serde_json::json!({"schemaVersion": 3, "project": {"attributes": {"slides-aspect-ratio": configuration}}}).to_string(),
        );
        write(
            root.path(),
            "talk.adoc",
            &format!("= Talk\n{header}\n== Slide\n\nBody.\n"),
        );
        success(&convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "dist"],
        ));
        let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
        if let Some(ratio) = expected {
            assert!(
                html.contains(&format!("data-aspect-ratio=\"{ratio}\"")),
                "{html}"
            );
        } else {
            assert!(!html.contains("data-aspect-ratio="), "{html}");
        }
    }
}

#[test]
fn invalid_slide_aspect_ratio_has_original_source_and_preserves_the_output_directory() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nOriginal.\n",
    );
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
        ],
    ));
    let files = ["index.html", ".adocweave-manifest.json"]
        .map(|file| (file, fs::read(root.path().join("dist").join(file)).unwrap()));
    for value in [
        "",
        "wide",
        "0:9",
        "16:0",
        "1:5",
        "5:1",
        "1.5:1",
        "16:9:1",
        "4294967296:1",
        "\" onload=\"alert(1)",
    ] {
        write(
            root.path(),
            "talk.adoc",
            &format!("= Talk\n:slides-aspect-ratio: {value}\n\n== Slide\n\nBody.\n"),
        );
        let output = convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
            ],
        );
        assert!(!output.status.success(), "{value}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("error[slides-invalid-aspect-ratio]"),
            "{stderr}"
        );
        assert!(stderr.contains("talk.adoc:2:"), "{stderr}");
        for (file, original) in &files {
            assert_eq!(
                fs::read(root.path().join("dist").join(file)).unwrap(),
                *original
            );
        }
    }
    write(
        root.path(),
        "talk.adoc",
        "= Talk\ninclude::settings.adoc[]\n\n== Slide\n\nBody.\n",
    );
    write(
        root.path(),
        "settings.adoc",
        ":slides-aspect-ratio: invalid\n",
    );
    let output = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("settings.adoc:1:"), "{stderr}");
    assert!(
        stderr.contains("error[slides-invalid-aspect-ratio]"),
        "{stderr}"
    );
    for (file, original) in &files {
        assert_eq!(
            fs::read(root.path().join("dist").join(file)).unwrap(),
            *original
        );
    }
}

#[test]
fn invalid_configured_slide_aspect_ratio_is_a_usage_error() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        ".adocweave.json",
        r#"{"schemaVersion":3,"project":{"attributes":{"slides-aspect-ratio":{"value":"invalid"}}}}"#,
    );
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n:slides-aspect-ratio: 16:9\n\n== Slide\n\nBody.\n",
    );
    let output = convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("slides-aspect-ratio"), "{stderr}");
    assert!(!stderr.contains("talk.adoc:"), "{stderr}");
    assert!(
        !stderr.contains("error[slides-invalid-aspect-ratio]"),
        "{stderr}"
    );
    assert!(!root.path().join("dist").exists());
}

#[cfg(unix)]
#[test]
fn helper_execution_does_not_inherit_project_node_loader_or_relative_path_entries() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::tempdir().unwrap();
    let installation = tempfile::tempdir().unwrap();
    let node = Command::new("node")
        .args(["-p", "process.execPath"])
        .output()
        .unwrap();
    assert!(node.status.success());
    let node = std::path::PathBuf::from(String::from_utf8(node.stdout).unwrap().trim());
    let helper = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/slides-helper/bin.mjs")
        .canonicalize()
        .unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Math\n\nlatexmath:[x^2]\n",
    );
    write(
        root.path(),
        "node",
        "#!/bin/sh\nprintf project-node > \"$TEST_NODE_MARKER\"\nexit 9\n",
    );
    fs::set_permissions(root.path().join("node"), fs::Permissions::from_mode(0o700)).unwrap();
    write(
        root.path(),
        "preload.cjs",
        "require('node:fs').writeFileSync(process.env.TEST_PRELOAD_MARKER, 'preload');\n",
    );
    symlink(&helper, installation.path().join("adocweave-slides-helper")).unwrap();
    write(
        installation.path(),
        "trusted-helper",
        "#!/bin/sh\nprintf '%s' \"$PWD\" > \"$TEST_CWD_MARKER\"\nexec \"$TEST_REAL_NODE\" \"$TEST_HELPER_MODULE\"\n",
    );
    fs::set_permissions(
        installation.path().join("trusted-helper"),
        fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let path = std::env::join_paths([Path::new("."), installation.path(), node.parent().unwrap()])
        .unwrap();
    for (output_directory, explicit) in [("default", false), ("explicit", true)] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_adocweave"));
        command
            .current_dir(root.path())
            .args([
                "convert",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                output_directory,
            ])
            .env("PATH", &path)
            .env("NODE_OPTIONS", "--require ./preload.cjs")
            .env("NODE_PATH", ".")
            .env("TEST_NODE_MARKER", root.path().join("node-started"))
            .env("TEST_PRELOAD_MARKER", root.path().join("preload-started"))
            .env("TEST_CWD_MARKER", root.path().join("helper-cwd"))
            .env("TEST_REAL_NODE", &node)
            .env("TEST_HELPER_MODULE", &helper);
        if explicit {
            command
                .arg("--slides-helper")
                .arg(installation.path().join("trusted-helper"));
        } else {
            command.env_remove("ADOCWEAVE_SLIDES_HELPER");
        }
        success(&command.output().unwrap());
        assert!(
            fs::read_to_string(root.path().join(output_directory).join("index.html"))
                .unwrap()
                .contains("math-rendered")
        );
    }
    assert!(!root.path().join("node-started").exists());
    assert!(!root.path().join("preload-started").exists());
    assert_eq!(
        fs::read_to_string(root.path().join("helper-cwd")).unwrap(),
        installation
            .path()
            .canonicalize()
            .unwrap()
            .to_str()
            .unwrap()
    );
}

#[test]
fn public_is_offline_and_private_resources_are_not_even_acquired() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Research\n\n[#method]\n== Method\n\n[%step]\n* One\n* Two\n\nimage::first.svg[Result]\n\n[.notes]\n--\nPRIVATE_NOTE\nimage::private.svg[PRIVATE_IMAGE]\nstem:[x^2]\ncite:[private]\n--\n\n=== Vertical\n\n== Last\n\n<<method>>\n",
    );
    write(root.path(), "first.svg", SVG);
    // There is deliberately no private.svg and no helper executable.
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist/talk",
            "--slides-helper",
            "/missing/helper",
            "--bibliography",
            "missing.json",
            "--csl-style",
            "missing-style.xml",
            "--csl-locale",
            "missing-locale.xml",
            "--math-macros",
            "missing-macros.json",
        ],
    );
    success(&output);
    assert!(output.stdout.is_empty());
    let html = fs::read_to_string(root.path().join("dist/talk/index.html")).unwrap();
    assert!(html.contains("data-fragment-index=\"0\""));
    assert!(html.contains("data-fragment-index=\"1\""));
    assert!(html.contains("id=\"method\""));
    assert!(html.contains("href=\"#method\""));
    assert!(html.contains("<img src=\"assets/"));
    assert!(!html.contains("PRIVATE"));
    assert!(!html.contains("private.svg"));
    assert!(!html.contains("notes.js"));
    let manifest =
        fs::read_to_string(root.path().join("dist/talk/.adocweave-manifest.json")).unwrap();
    assert!(!manifest.contains("private"));
    assert!(!manifest.contains("first.svg"));
    assert!(manifest.contains("sizeBytes"));
    let reader = adocweave_project::open_managed_bundle(
        &root.path().join("dist/talk").canonicalize().unwrap(),
        Default::default(),
        &adocweave_core::NeverCancel,
    )
    .unwrap();
    let image = reader
        .manifest()
        .files
        .iter()
        .find(|file| file.media_type == adocweave_project::BundleMediaType::Svg)
        .unwrap();
    assert!(
        String::from_utf8(reader.read_file(&image.path).unwrap().1)
            .unwrap()
            .contains("結果")
    );
}

#[test]
fn presenter_to_public_removes_private_images_plugin_and_manifest_entries() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nPublic.\n\n[.notes]\n--\nPRIVATE_NOTE\nimage::private.svg[PRIVATE_ALT]\n--\n",
    );
    write(root.path(), "private.svg", SVG);
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--audience",
            "presenter",
        ],
    ));
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(root.path().join("dist/slides.json")).unwrap()).unwrap();
    assert_eq!(
        metadata,
        serde_json::json!({"schema_version":1,"audience":"presenter"})
    );
    let old = adocweave_project::open_managed_bundle(
        &root.path().join("dist").canonicalize().unwrap(),
        Default::default(),
        &adocweave_core::NeverCancel,
    )
    .unwrap();
    let private_image = old
        .manifest()
        .files
        .iter()
        .find(|file| file.media_type == adocweave_project::BundleMediaType::Svg)
        .unwrap()
        .path
        .clone();
    assert!(
        fs::read_to_string(root.path().join("dist/index.html"))
            .unwrap()
            .contains("PRIVATE_NOTE")
    );
    assert!(
        fs::read_to_string(root.path().join("dist/index.html"))
            .unwrap()
            .contains("<img src=\"assets/")
    );
    success(&convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    ));
    let metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(root.path().join("dist/slides.json")).unwrap()).unwrap();
    assert_eq!(
        metadata,
        serde_json::json!({"schema_version":1,"audience":"public"})
    );
    assert!(!root.path().join("dist").join(private_image).exists());
    assert!(!root.path().join("dist/assets/notes.js").exists());
    assert!(!root.path().join("dist/licenses/marked.txt").exists());
    for file in ["index.html", ".adocweave-manifest.json"] {
        assert!(
            !fs::read_to_string(root.path().join("dist").join(file))
                .unwrap()
                .contains("PRIVATE")
        );
    }
}

#[test]
fn ordinary_convert_still_keeps_notes_and_writes_html_to_stdout() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n[.notes]\n--\nPRIVATE_NOTE\n--\n",
    );
    let output = convert(root.path(), &["talk.adoc"]);
    success(&output);
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("PRIVATE_NOTE")
    );
    assert!(!root.path().join(".adocweave-manifest.json").exists());
}

#[test]
fn helper_failures_and_invalid_local_data_never_save_raw_math() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n:stem: latexmath\n\n== Slide\n\nlatexmath:[E=mc^2].\n",
    );
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--slides-helper",
            "/missing/helper",
        ],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("slides-helper-not-found"));
    assert!(!root.path().join("dist").exists());
    write(root.path(), "macros.json", "[{\n invalid }]");
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--math-macros",
            "macros.json",
            "--slides-helper",
            "/missing/helper",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("macros.json:2:"), "{stderr}");
    assert!(stderr.contains("invalid math macro JSON"), "{stderr}");
    assert!(!stderr.contains("slides-helper-not-found"), "{stderr}");
    assert!(!root.path().join("dist").exists());
}

#[test]
fn visible_citations_require_explicit_data_and_reject_mixed_bibliography_modes_first() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\ncite:[shared].\n",
    );
    let output = convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("supply --bibliography"));
    for manual_key in ["shared", "unrelated"] {
        write(
            root.path(),
            "talk.adoc",
            &format!(
                "= Talk\n\n== Slide\n\ncite:[shared].\n\n[bibliography]\n* [[[{manual_key}]]] Hand-written entry.\n"
            ),
        );
        let output = convert(
            root.path(),
            &[
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
                "--bibliography",
                "missing.json",
                "--csl-style",
                "missing.xml",
                "--csl-locale",
                "missing-locale.xml",
                "--slides-helper",
                "/missing/helper",
            ],
        );
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("slides-bibliography-mode-conflict"),
            "{stderr}"
        );
        assert!(!stderr.contains("cannot open"), "{stderr}");
        assert!(!root.path().join("dist").exists());
    }
}

#[test]
fn local_css_is_linked_after_the_fixed_theme_in_author_order_and_updated_by_digest() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "talk.adoc", "= Talk\n\n== Slide\n\nText.\n");
    write(root.path(), "z-first.css", ".reveal { color: red; }\n");
    write(root.path(), "a-last.css", ".reveal { color: green; }\n");
    let arguments = [
        "talk.adoc",
        "--to",
        "revealjs",
        "--output",
        "dist",
        "--css",
        "z-first.css",
        "--css",
        "a-last.css",
    ];
    success(&convert(root.path(), &arguments));
    let reader = adocweave_project::open_managed_bundle(
        &root.path().join("dist").canonicalize().unwrap(),
        Default::default(),
        &adocweave_core::NeverCancel,
    )
    .unwrap();
    let find = |content: &[u8]| {
        reader
            .manifest()
            .files
            .iter()
            .find(|file| {
                file.media_type == adocweave_project::BundleMediaType::Css
                    && reader.read_file(&file.path).unwrap().1 == content
            })
            .unwrap()
            .path
            .clone()
    };
    let first = find(b".reveal { color: red; }\n");
    let last = find(b".reveal { color: green; }\n");
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    assert!(html.find("assets/theme.css").unwrap() < html.find(&first).unwrap());
    assert!(html.find(&first).unwrap() < html.find(&last).unwrap());
    write(root.path(), "a-last.css", ".reveal { color: blue; }\n");
    success(&convert(root.path(), &arguments));
    assert!(root.path().join("dist").join(first).exists());
    assert!(!root.path().join("dist").join(last).exists());
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--css-url",
            "https://example.com/theme.css",
        ],
    );
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("--css-url apply only to ordinary HTML")
    );
}

#[test]
fn slide_footnotes_are_per_slide_and_notes_do_not_change_body_numbers() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== First\n\nPublic footnote:shared[Public footnote text].\n\n[.notes]\n--\nPRIVATE_NOTE footnote:private[PRIVATE_FOOTNOTE].\nAnother footnote:private_second[PRIVATE_SECOND].\n--\n\n== Last\n\nAgain footnote:shared[].\n",
    );
    let mut body = None;
    for audience in ["public", "presenter"] {
        success(&convert(
            root.path(),
            &[
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                audience,
                "--audience",
                audience,
            ],
        ));
        let html = fs::read_to_string(root.path().join(audience).join("index.html")).unwrap();
        assert!(html.contains("slides-body-s2-footnote-1"), "{html}");
        assert!(html.contains("slides-body-s3-footnote-1"), "{html}");
        assert!(!html.contains("slides-body-s2-footnote-2"));
        if audience == "public" {
            assert!(!html.contains("PRIVATE"));
            body = Some(html);
        } else {
            assert!(html.contains("slides-notes-s2-footnote-1"), "{html}");
            assert!(html.contains("slides-notes-s2-footnote-2"), "{html}");
            assert!(html.contains("PRIVATE_FOOTNOTE"));
            assert!(body.as_ref().unwrap().contains("Public footnote text"));
        }
    }
}

#[test]
fn slide_cover_uses_header_attributes_and_prefers_existing_author_lines() {
    let dir = tempfile::tempdir().unwrap();
    let cover = |header: &str| {
        write(
            dir.path(),
            "cover.adoc",
            &format!("= 研究発表\n{header}\n== 内容\n\n本文です。\n"),
        );
        let output = convert(
            dir.path(),
            &[
                "cover.adoc",
                "--no-config",
                "--to",
                "revealjs",
                "--single-file",
            ],
        );
        success(&output);
        let html = String::from_utf8(output.stdout).unwrap();
        html.split_once("</h1>\n")
            .unwrap()
            .1
            .split_once("</div>")
            .unwrap()
            .0
            .to_owned()
    };
    assert_eq!(cover(""), "");
    assert_eq!(cover(":author:\n:orgname:\n"), "");
    assert_eq!(
        cover(":author: A\n:author!:\n:orgname: B\n:orgname!:\n"),
        ""
    );
    assert_eq!(
        cover(":author: 山田 太郎\n"),
        "<p class=\"author\">山田 太郎</p>\n"
    );
    assert_eq!(
        cover(":orgname: ○○大学 △△研究科\n"),
        "<p class=\"orgname\">○○大学 △△研究科</p>\n"
    );
    let byline = "山田 太郎 <author@example.org>\n";
    let author = "<p class=\"author\">山田 太郎 &lt;author@example.org&gt;</p>\n";
    assert_eq!(cover(byline), author);
    assert_eq!(cover(&format!("{byline}:author: 重複\n")), author);
    assert_eq!(
        cover(&format!(
            "{byline}v1, 2025-01-01\n:author!:\n:orgname: 大学\n"
        )),
        format!(
            "{author}<p class=\"orgname\">大学</p>\n<p class=\"revision\">v1 — 2025-01-01</p>\n"
        ),
    );

    let header = concat!(
        ":author: 最初\n:family: 山田\n:author: {family} & <太郎>\n",
        ":orgname: 旧所属\n:school: 大学\n:orgname: {school} & <script>\n",
        "\n:author: 本文\n:orgname: 本文\n"
    );
    assert_eq!(
        cover(header),
        concat!(
            "<p class=\"author\">山田 &amp; &lt;太郎&gt;</p>\n",
            "<p class=\"orgname\">大学 &amp; &lt;script&gt;</p>\n"
        )
    );
    let normal = convert(dir.path(), &["cover.adoc", "--no-config"]);
    success(&normal);
    let html = String::from_utf8(normal.stdout).unwrap();
    assert!(!html.contains("class=\"author\"") && !html.contains("class=\"orgname\""));
}

#[test]
fn slide_page_keeps_header_language_and_uses_the_ordinary_empty_default() {
    let root = tempfile::tempdir().unwrap();
    for (header, expected) in [(":lang: ja\n", "ja"), ("", "")] {
        write(
            root.path(),
            "talk.adoc",
            &format!("= Talk\n{header}\n== Slide\n\n研究.\n"),
        );
        success(&convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "dist"],
        ));
        assert!(
            fs::read_to_string(root.path().join("dist/index.html"))
                .unwrap()
                .contains(&format!("<html lang=\"{expected}\">"))
        );
    }
}

#[test]
fn output_requires_a_dedicated_directory_and_ordinary_options_are_rejected() {
    let root = tempfile::tempdir().unwrap();
    write(root.path(), "talk.adoc", "= Talk\n\n== Slide\n\nText.\n");
    for args in [
        vec!["talk.adoc", "--to", "revealjs"],
        vec!["talk.adoc", "--to", "revealjs", "--output", "."],
        vec![
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--complete",
        ],
        vec![
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--css",
            "missing.css",
        ],
        vec!["talk.adoc", "--output", "dist"],
        vec!["talk.adoc", "--audience", "presenter"],
    ] {
        assert!(!convert(root.path(), &args).status.success(), "{args:?}");
    }
    let path = root.path().to_str().unwrap();
    assert!(
        !convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", path]
        )
        .status
        .success()
    );
    assert!(!root.path().join("dist").exists());
}

#[test]
fn source_and_include_directories_and_unknown_or_edited_files_are_preserved() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("chapters")).unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\ninclude::chapters/part.adoc[]\n",
    );
    write(root.path(), "chapters/part.adoc", "== Slide\n\nText.\n");
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--include",
            "--to",
            "revealjs",
            "--output",
            "chapters",
        ],
    );
    assert!(!output.status.success());
    assert!(!root.path().join("chapters/index.html").exists());
    success(&convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    ));
    write(root.path(), "dist/manual.txt", "MANUAL");
    assert!(
        !convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "dist"]
        )
        .status
        .success()
    );
    assert_eq!(
        fs::read_to_string(root.path().join("dist/manual.txt")).unwrap(),
        "MANUAL"
    );
    fs::remove_file(root.path().join("dist/manual.txt")).unwrap();
    write(root.path(), "dist/index.html", "HAND_EDITED");
    assert!(
        !convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "dist"]
        )
        .status
        .success()
    );
    assert_eq!(
        fs::read_to_string(root.path().join("dist/index.html")).unwrap(),
        "HAND_EDITED"
    );
}

#[test]
fn body_cannot_link_to_note_only_targets_and_unsafe_svg_cannot_be_saved() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\n<<secret>>\n\n[.notes]\n--\n[#secret]\nPrivate target.\n--\n",
    );
    let output = convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("slides-note-only-reference"));
    assert!(!root.path().join("dist").exists());
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nimage::unsafe.svg[Figure]\n",
    );
    write(
        root.path(),
        "unsafe.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script></svg>",
    );
    let output = convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    );
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("slides-unsafe-svg"), "{error}");
    assert!(error.contains("unsafe.svg: 1:"), "{error}");
    assert!(error.contains("prohibited element <script>"), "{error}");
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n:file: unsafe\n\n== Slide\n\nimage::{file}.svg[Plot]\n",
    );
    let output = convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--single-file"],
    );
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("{file}.svg: 1:"), "{error}");
    assert!(!error.contains("unsafe.svg"), "{error}");
    assert!(!root.path().join("dist").exists());
}

#[test]
fn public_reference_ids_are_independent_of_private_notes_and_unrelated_prose_edits() {
    let root = tempfile::tempdir().unwrap();
    let ids = |html: &str| {
        html.split("id=\"")
            .skip(1)
            .map(|part| part.split('"').next().unwrap().to_owned())
            .filter(|id| !id.starts_with("slides-notes-"))
            .collect::<Vec<_>>()
    };
    let mut previous_public = None;
    let mut previous_ids = None;
    for (padding, prose) in [
        ("PRIVATE", "Visible."),
        ("PRIVATE ".repeat(200).as_str(), "Visible."),
        ("PRIVATE", "Unrelated public prose was edited here."),
    ] {
        write(
            root.path(),
            "talk.adoc",
            &format!(
                "= Talk\n\n== First\n\n{prose} cite:[manual] footnote:shared[cite:[manual]].\n\n[.notes]\n--\n{padding} footnote:[Private note]. cite:[manual].\n--\n\n== Last\n\nAgain footnote:shared[] and footnote:[Second]. See xref:#manual[].\n\n[bibliography]\n==== References\n\n* [[[manual]]] Entry.\n"
            ),
        );
        for audience in ["public", "presenter"] {
            success(&convert(
                root.path(),
                &[
                    "--no-config",
                    "talk.adoc",
                    "--to",
                    "revealjs",
                    "--output",
                    audience,
                    "--audience",
                    audience,
                    "--slides-helper",
                    "/missing/helper",
                ],
            ));
            let html = fs::read_to_string(root.path().join(audience).join("index.html")).unwrap();
            check_fragment_targets(&html);
            if let Some(expected) = &previous_ids {
                assert_eq!(&ids(&html), expected);
            } else {
                previous_ids = Some(ids(&html));
            }
            if audience == "public" && prose == "Visible." {
                if let Some(expected) = &previous_public {
                    assert_eq!(&html, expected);
                } else {
                    previous_public = Some(html.clone());
                }
            }
            assert!(
                html.contains("id=\"slides-body-s3-footnote-ref-1\""),
                "{html}"
            );
            assert!(
                html.contains("id=\"slides-body-s3-footnote-ref-2\""),
                "{html}"
            );
            assert!(html.contains("id=\"slides-body-bib-ref-1\""), "{html}");
            assert!(html.contains("id=\"slides-body-bib-ref-2\""), "{html}");
            assert!(
                html.contains("slides-body-s2-footnote-1-bib-ref-1"),
                "{html}"
            );
            assert!(
                html.contains("slides-body-s3-footnote-1-bib-ref-1"),
                "{html}"
            );
        }
    }
}

#[test]
fn leading_notes_do_not_create_public_slides_and_page_titles_use_display_text() {
    let root = tempfile::tempdir().unwrap();
    let body = "== First *bold*\n\nBody.\n";
    write(root.path(), "talk.adoc", body);
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "plain",
        ],
    ));
    let plain = fs::read_to_string(root.path().join("plain/index.html")).unwrap();
    write(
        root.path(),
        "talk.adoc",
        &format!("[.notes]\n--\nPRIVATE\n--\n\n{body}"),
    );
    for audience in ["public", "presenter"] {
        success(&convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                audience,
                "--audience",
                audience,
            ],
        ));
        let html = fs::read_to_string(root.path().join(audience).join("index.html")).unwrap();
        assert!(html.contains("<title>First bold</title>"), "{html}");
        assert!(!html.contains("id=\"_preamble\""), "{html}");
        assert_eq!(html.contains("PRIVATE"), audience == "presenter");
        if audience == "public" {
            assert_eq!(html, plain);
        }
    }
    write(
        root.path(),
        "talk.adoc",
        "= Talk *bold* footnote:[title note]\n:topic: resolved\n\n== {topic} _group_\n\n=== Child\n\nBody.\n",
    );
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "display",
        ],
    ));
    let html = fs::read_to_string(root.path().join("display/index.html")).unwrap();
    assert!(
        html.contains("<title>Talk bold title note</title>"),
        "{html}"
    );
    assert!(
        html.contains("role=\"group\" aria-label=\"resolved group\""),
        "{html}"
    );
    write(root.path(), "talk.adoc", "[.notes]\n--\nPRIVATE\n--\n");
    let output = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "empty",
        ],
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("slides-empty-deck"));
    assert!(!root.path().join("empty").exists());
    write(root.path(), "talk.adoc", "Visible paragraph.\n");
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "fallback",
        ],
    ));
    assert!(
        fs::read_to_string(root.path().join("fallback/index.html"))
            .unwrap()
            .contains("<title>Slides</title>")
    );
}

#[test]
fn hidden_heading_inline_anchors_have_a_specific_source_diagnostic() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\ninclude::part.adoc[]\n\n== Last\n\n<<foo>>\n",
    );
    write(
        root.path(),
        "part.adoc",
        "[%notitle]\n== [[foo]]Hidden\n\nBody.\n",
    );
    let output = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("part.adoc:2:4: error[slides-hidden-heading-anchor-unsupported]"),
        "{stderr}"
    );
    assert!(stderr.contains("[#id%notitle]"), "{stderr}");
    assert!(!root.path().join("dist").exists());
    success(&convert(root.path(), &["--no-config", "talk.adoc"]));
    write(
        root.path(),
        "part.adoc",
        "[#foo%notitle]\n== Hidden\n\nBody.\n",
    );
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
        ],
    ));
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    assert!(html.contains("href=\"#foo\""));
    check_fragment_targets(&html);
}

#[test]
fn private_manual_citations_are_excluded_from_public_csl_and_reject_presenter_mixing() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\ncite:[shared].\n\n[.notes]\n--\n[bibliography]\n* [[[shared]]] PRIVATE manual entry.\n--\n",
    );
    for audience in ["public", "presenter"] {
        let output = convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "manual",
                "--audience",
                audience,
            ],
        );
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("talk.adoc:5:1: error[slides-note-only-reference]"),
            "{stderr}"
        );
        assert!(
            !stderr.contains("slides-citation-data-required"),
            "{stderr}"
        );
        assert!(!root.path().join("manual").exists());
    }
    write(
        root.path(),
        "references.json",
        r#"[{"id":"shared","type":"book","title":"Public external work"}]"#,
    );
    write(
        root.path(),
        "style.csl",
        include_str!("../../../packages/slides-helper/fixtures/numeric.csl"),
    );
    write(
        root.path(),
        "locale.xml",
        include_str!("../../../packages/slides-helper/fixtures/locale-en-US.xml"),
    );
    let helper = helper_bin();
    for audience in ["public", "presenter"] {
        let output = convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                audience,
                "--audience",
                audience,
                "--slides-helper",
                &helper,
                "--bibliography",
                "references.json",
                "--csl-style",
                "style.csl",
                "--csl-locale",
                "locale.xml",
            ],
        );
        if audience == "presenter" {
            assert!(!output.status.success());
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("slides-bibliography-mode-conflict"),
                "{stderr}"
            );
            assert!(!root.path().join(audience).exists());
            continue;
        }
        success(&output);
        let html = fs::read_to_string(root.path().join(audience).join("index.html")).unwrap();
        assert!(html.contains("Public external work"), "{html}");
        assert_eq!(html.matches("<h2>References</h2>").count(), 1, "{html}");
        assert_eq!(html.contains("PRIVATE"), audience == "presenter");
        check_fragment_targets(&html);
    }
}

#[test]
fn included_stem_positional_language_overrides_the_document_setting() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n:stem: asciimath\n\n== Slide\n\ninclude::part.adoc[]\n",
    );
    write(
        root.path(),
        "part.adoc",
        "[stem#energy,tex]\n++++\nE=mc^2\n++++\n",
    );
    let helper = helper_bin();
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "latex",
            "--slides-helper",
            &helper,
        ],
    ));
    let html = fs::read_to_string(root.path().join("latex/index.html")).unwrap();
    assert!(html.contains("class=\"math-rendered\""), "{html}");
    assert!(html.contains("id=\"energy\""));
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n:stem: unknown-document-engine\n\n== Slide\n\ninclude::part.adoc[]\n",
    );
    write(
        root.path(),
        "part.adoc",
        "[stem,asciimath]\n++++\nx\n++++\n",
    );
    let output = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "ascii",
            "--slides-helper",
            "/missing/helper",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("part.adoc:1:1: error[slides-math-unsupported]"),
        "{stderr}"
    );
    assert!(!stderr.contains("stem=unknown-document-engine"), "{stderr}");
    assert!(!root.path().join("ascii").exists());
}

#[test]
fn unsupported_reveal_presentation_metadata_has_original_position_errors() {
    let root = tempfile::tempdir().unwrap();
    for source in [
        "[background-color=yellow]\n== Slide\n",
        "[background-image=missing.png]\n== Slide\n",
        "[background-video=missing.webm]\n== Slide\n",
        "[background-iframe=https://example.test/]\n== Slide\n",
        "[background-size=cover,background-opacity=0.5]\n== Slide\n",
        "[transition=zoom,transition-speed=fast,state=overview,data-custom=value]\n== Slide\n",
        "[%auto-animate]\n== Slide\n",
        "[options=\"auto-animate,auto-animate-restart\"]\n== Slide\n",
        "[.r-fit-text]\nLarge.\n",
        "[.r-stack.r-stretch.stretch]\n--\nContent.\n--\n",
    ] {
        write(root.path(), "talk.adoc", "= Talk\n\ninclude::part.adoc[]\n");
        write(root.path(), "part.adoc", source);
        let output = convert(
            root.path(),
            &[
                "--no-config",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
            ],
        );
        assert!(!output.status.success(), "{source}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("part.adoc:1:"), "{stderr}");
        assert!(
            stderr.contains("error[slides-unsupported-option]"),
            "{stderr}"
        );
        assert!(!root.path().join("dist").exists());
        success(&convert(root.path(), &["--no-config", "talk.adoc"]));
    }
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n[.custom%unnumbered,custom=value]\n== Slide\n\n[.custom,background-color=yellow,data-custom=value]\nGeneral metadata.\n",
    );
    success(&convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
        ],
    ));
}

#[test]
fn unsupported_speaker_note_forms_fail_at_their_original_source() {
    let root = tempfile::tempdir().unwrap();
    for marker in [
        "[NOTE.speaker]",
        "[NOTE.aside]",
        "[NOTE.notes]",
        "[.aside]",
        "[.speaker]",
    ] {
        write(
            root.path(),
            "talk.adoc",
            "= Talk\n\n== Slide\n\ninclude::part.adoc[]\n",
        );
        write(
            root.path(),
            "part.adoc",
            &format!("{marker}\n--\nSECRET\n--\n"),
        );
        for audience in ["public", "presenter"] {
            let output = convert(
                root.path(),
                &[
                    "--no-config",
                    "talk.adoc",
                    "--to",
                    "revealjs",
                    "--output",
                    "dist",
                    "--audience",
                    audience,
                ],
            );
            assert!(!output.status.success(), "{marker}: {audience}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains("slides-invalid-notes"), "{stderr}");
            assert!(stderr.contains("part.adoc:"), "{stderr}");
            assert!(!root.path().join("dist").exists());
        }
        let ordinary = convert(root.path(), &["--no-config", "talk.adoc"]);
        success(&ordinary);
        assert!(String::from_utf8_lossy(&ordinary.stdout).contains("SECRET"));
    }
}

#[test]
fn finite_fragment_syntax_rejects_effect_ordering_inline_and_note_steps() {
    let root = tempfile::tempdir().unwrap();
    for (source, expected) in [
        ("[.fragment]\nParagraph.\n", "slides-unsupported-fragment"),
        (
            "[%step,fragment-index=8]\n* Item\n",
            "slides-unsupported-fragment",
        ),
        ("An [.fragment]#inline# effect.\n", "slides-inline-step"),
        ("An [%step]#inline# effect.\n", "slides-inline-step"),
        (
            "[.notes]\n--\n[%step]\n* Note item\n--\n",
            "slides-invalid-step",
        ),
    ] {
        write(
            root.path(),
            "talk.adoc",
            &format!("= Talk\n\n== Slide\n\n{source}"),
        );
        let output = convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "dist"],
        );
        assert!(!output.status.success(), "{source}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(!root.path().join("dist").exists());
    }
}

#[cfg(unix)]
#[test]
fn symbolic_links_in_output_ancestors_and_images_are_rejected() {
    use std::os::unix::fs::symlink;
    let root = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(root.path(), "talk.adoc", "= Talk\n\n== Slide\n\nText.\n");
    symlink(outside.path(), root.path().join("linked")).unwrap();
    assert!(
        !convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "linked/dist"]
        )
        .status
        .success()
    );
    assert!(!outside.path().join("dist").exists());
    write(outside.path(), "plot.svg", SVG);
    symlink(
        outside.path().join("plot.svg"),
        root.path().join("plot.svg"),
    )
    .unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nimage::plot.svg[Plot]\n",
    );
    assert!(
        !convert(
            root.path(),
            &["talk.adoc", "--to", "revealjs", "--output", "dist"]
        )
        .status
        .success()
    );
    assert!(!root.path().join("dist").exists());
}

fn helper_bin() -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/slides-helper/bin.mjs")
        .to_string_lossy()
        .into_owned()
}

#[test]
fn configured_math_extensions_reach_directory_single_file_and_presenter_output() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        ".adocweave.json",
        r#"{"schemaVersion":3,"project":{"math":{"extensions":["mathtools","cancel","color"]}}}"#,
    );
    write(
        root.path(),
        "talk.adoc",
        r"= Extensions
:stem: latexmath
:eqnums:

== Process

[stem]
++++
\begin{equation}
dX_t = \colorbox{pink}{$f(t,X_t)$}\,dt + \colorbox{lightblue}{$g(t)$}\,dB_t
\label{process}
\end{equation}
++++

Cancellation: latexmath:[\cancel{x}+\cancelto{0}{y}].
Definition: latexmath:[a\coloneqq b\eqqcolon c].
Reference: latexmath:[\eqref{process}].
Framed: latexmath:[\definecolor{accent}{RGB}{255,128,64}\fcolorbox{accent}{lightblue}{$x^2+1$}].

[.notes]
--
latexmath:[\textcolor{red}{z}]
--
",
    );
    let helper = helper_bin();
    for mode in ["directory", "single", "presenter"] {
        let mut args = vec!["talk.adoc", "--to", "revealjs", "--slides-helper", &helper];
        if mode == "single" {
            args.push("--single-file");
        } else {
            args.extend(["--output", mode]);
        }
        if mode == "presenter" {
            args.extend(["--audience", "presenter"]);
        }
        let output = convert(root.path(), &args);
        success(&output);
        let html = if mode == "single" {
            String::from_utf8(output.stdout).unwrap()
        } else {
            fs::read_to_string(root.path().join(mode).join("index.html")).unwrap()
        };
        assert!(
            html.contains("fill=\"pink\""),
            "{mode}: missing pink highlight"
        );
        assert!(
            html.contains("fill=\"lightblue\""),
            "{mode}: missing blue highlight"
        );
        assert_eq!(html.contains("fill=\"red\""), mode == "presenter");
        assert!(html.contains("fill=\"#ff8040\""));
        assert!(!html.contains("data-bgcolor"));
        check_fragment_targets(&html);
    }
}

#[test]
fn omitted_and_empty_math_extensions_keep_ams_but_reject_extension_commands() {
    let root = tempfile::tempdir().unwrap();
    let helper = helper_bin();
    for config in [
        r#"{"schemaVersion":3}"#,
        r#"{"schemaVersion":3,"project":{"math":{"extensions":[]}}}"#,
    ] {
        write(root.path(), ".adocweave.json", config);
        write(
            root.path(),
            "talk.adoc",
            "= Talk\n:stem: latexmath\n:eqnums:\n\n== Formula\n\n[stem]\n++++\n\\begin{equation}x=1\\label{x}\\end{equation}\n++++\n\nlatexmath:[\\eqref{x}]\n",
        );
        let args = [
            "talk.adoc",
            "--to",
            "revealjs",
            "--single-file",
            "--slides-helper",
            &helper,
        ];
        let output = convert(root.path(), &args);
        success(&output);
        check_fragment_targets(&String::from_utf8(output.stdout).unwrap());
        write(
            root.path(),
            "talk.adoc",
            "= Talk\n\n== Formula\n\nlatexmath:[\\colorbox{pink}{$x$}]\n",
        );
        let output = convert(root.path(), &args);
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("invalid-tex"));
    }
}

#[test]
fn math_color_does_not_permit_remote_paints_through_the_real_helper() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        ".adocweave.json",
        r#"{"schemaVersion":3,"project":{"math":{"extensions":["color"]}}}"#,
    );
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Formula\n\nlatexmath:[\\textcolor{url(https://example.invalid/paint.svg)}{x}]\n",
    );
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--single-file",
            "--slides-helper",
            &helper_bin(),
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("unsupported math SVG attribute"),
        "{stderr}"
    );
}

fn check_fragment_targets(html: &str) {
    let ids = html
        .split("id=\"")
        .skip(1)
        .map(|part| part.split('"').next().unwrap())
        .collect::<Vec<_>>();
    let unique = ids
        .iter()
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids.len(), unique.len(), "duplicate IDs in {html}");
    for part in html.split("href=\"#").skip(1) {
        let target = part.split('"').next().unwrap();
        assert!(
            unique.contains(target),
            "missing fragment target {target} in {html}"
        );
    }
}

#[test]
fn shared_footnote_math_and_citations_use_first_reference_order_and_safe_placement_ids() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        concat!(
            "= Talk\n:eqnums:\n\n== First\n\ncite:[before]. First footnote:shared[]. Then cite:[after].\n\n",
            "[.notes]\n--\nNotes footnote:private[latexmath:[y=2], cite:[inside].].\n--\n\n",
            "== Last\n\nDefinition footnote:shared[Inline latexmath:[x=1], cite:[inside].].\n\n",
            "[.notes]\n--\nAgain footnote:private[].\n--\n"
        ),
    );
    write(
        root.path(),
        "references.json",
        r#"[{"id":"before","title":"Before"},{"id":"inside","title":"Inside"},{"id":"after","title":"After"}]"#,
    );
    write(
        root.path(),
        "style.csl",
        include_str!("../../../packages/slides-helper/fixtures/numeric.csl"),
    );
    write(
        root.path(),
        "locale.xml",
        include_str!("../../../packages/slides-helper/fixtures/locale-en-US.xml"),
    );
    let helper = helper_bin();
    let args = [
        "talk.adoc",
        "--to",
        "revealjs",
        "--output",
        "dist",
        "--audience",
        "presenter",
        "--slides-helper",
        &helper,
        "--bibliography",
        "references.json",
        "--csl-style",
        "style.csl",
        "--csl-locale",
        "locale.xml",
    ];
    success(&convert(root.path(), &args));
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    check_fragment_targets(&html);
    assert!(!html.contains("<code class=\"math-latex\""), "{html}");
    assert_eq!(html.matches("class=\"math-rendered\"").count(), 4, "{html}");
    assert!(
        html.contains("slides-body-s2-footnote-1-body-m0-i"),
        "{html}"
    );
    assert!(
        html.contains("slides-body-s3-footnote-1-body-m0-i"),
        "{html}"
    );
    assert!(
        html.contains("slides-notes-s2-footnote-1-notes-m0-i"),
        "{html}"
    );
    let bibliography = html.split("id=\"slides-body-references\"").nth(1).unwrap();
    let before = bibliography.find("slides-body-bib-before").unwrap();
    let inside = bibliography.find("slides-body-bib-inside").unwrap();
    let after = bibliography.find("slides-body-bib-after").unwrap();
    assert!(before < inside && inside < after, "{bibliography}");
    assert!(
        bibliography.contains("href=\"#slides-body-s2-footnote-1-bib-ref-"),
        "{bibliography}"
    );
    assert!(
        bibliography.contains("href=\"#slides-body-s3-footnote-1-bib-ref-"),
        "{bibliography}"
    );
    assert_eq!(html.matches("id=\"slides-body-bib-inside\"").count(), 1);
    assert_eq!(html.matches("id=\"slides-notes-bib-inside\"").count(), 1);
    assert!(
        root.path()
            .join("dist/licenses/mathjax-license.txt")
            .exists()
    );
    assert!(
        root.path()
            .join("dist/licenses/citations-license.txt")
            .exists()
    );
}

#[test]
fn manual_only_citations_in_shared_footnotes_need_no_helper_or_external_library() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== First\n\nFirst footnote:shared[cite:[manual].].\n\n[bibliography]\n==== References\n\n* [[[manual]]] Hand-written entry.\n\n== Last\n\nAgain footnote:shared[].\n\n[.notes]\n--\nNotes footnote:private[cite:[manual].].\n--\n",
    );
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--audience",
            "presenter",
            "--slides-helper",
            "/missing/helper",
        ],
    ));
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    check_fragment_targets(&html);
    assert_eq!(html.matches("href=\"#manual\"").count(), 3, "{html}");
    assert!(
        html.contains("href=\"#slides-body-s2-footnote-1-bib-ref-"),
        "{html}"
    );
    assert!(
        html.contains("href=\"#slides-body-s3-footnote-1-bib-ref-"),
        "{html}"
    );
    assert!(!html.contains("slides-body-references"));
    assert!(
        !root
            .path()
            .join("dist/licenses/citations-license.txt")
            .exists()
    );
}

#[test]
fn plain_footnotes_and_public_note_only_dependencies_are_never_acquired() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== First\n\nPlain footnote:[Shared *detail*].\n\n.Private latexmath:[x] cite:[secret]\n[.notes]\n--\nNotes footnote:[anchor:private[] latexmath:[y] cite:[secret].].\n--\n",
    );
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--slides-helper",
            "/missing/helper",
            "--math-macros",
            "missing-macros.json",
            "--bibliography",
            "missing.json",
            "--csl-style",
            "missing.csl",
            "--csl-locale",
            "missing.xml",
        ],
    ));
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    assert!(html.contains("Shared <strong>detail</strong>"));
    assert!(!html.contains("secret"), "{html}");
    assert!(!html.contains("licenses/mathjax-license.txt"));
}

#[test]
fn footnote_only_macros_are_loaded_and_helper_errors_keep_the_included_definition_location() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\ninclude::part.adoc[]\n",
    );
    write(
        root.path(),
        "part.adoc",
        "First footnote:shared[latexmath:[\\custom]].\n",
    );
    write(
        root.path(),
        "macros.json",
        r#"[{"name":"custom","definition":"x+1"}]"#,
    );
    let helper = helper_bin();
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--slides-helper",
            &helper,
            "--math-macros",
            "macros.json",
            "--bibliography",
            "missing.json",
            "--csl-style",
            "missing.csl",
            "--csl-locale",
            "missing.xml",
        ],
    ));
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    check_fragment_targets(&html);
    assert_eq!(html.matches("class=\"math-rendered\"").count(), 1);
    write(
        root.path(),
        "part.adoc",
        "First footnote:shared[latexmath:[\\undefinedAdocWeaveMacro]].\n",
    );
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "failed",
            "--slides-helper",
            &helper,
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("part.adoc:1:"), "{stderr}");
    assert!(stderr.contains("Undefined control sequence"), "{stderr}");
    assert!(!root.path().join("failed").exists());
}

#[test]
fn footnote_citation_errors_are_checked_before_library_reads_and_save() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nFirst footnote:[cite:[absent]].\n",
    );
    let output = convert(
        root.path(),
        &["talk.adoc", "--to", "revealjs", "--output", "dist"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(stderr.contains("talk.adoc:5:"), "{stderr}");
    assert!(stderr.contains("slides-citation-data-required"), "{stderr}");
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nFirst footnote:[cite:[manual]].\n\n[bibliography]\n==== References\n\n* [[[manual]]] Entry.\n",
    );
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--bibliography",
            "missing.json",
        ],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    assert!(
        stderr.contains("slides-bibliography-mode-conflict"),
        "{stderr}"
    );
    assert!(!stderr.contains("cannot open"), "{stderr}");
    assert!(!root.path().join("dist").exists());
}

#[test]
fn caption_footnote_equations_belong_to_their_visible_owner() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\n.Caption footnote:[latexmath:[x]].\nimage::figure.svg[Figure]\n\n.Private footnote:[latexmath:[y] cite:[private]].\n[.notes]\n--\nPrivate.\n--\n",
    );
    write(root.path(), "figure.svg", SVG);
    let helper = helper_bin();
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--slides-helper",
            &helper,
            "--bibliography",
            "missing.json",
            "--csl-style",
            "missing.csl",
            "--csl-locale",
            "missing.xml",
        ],
    ));
    let html = fs::read_to_string(root.path().join("dist/index.html")).unwrap();
    check_fragment_targets(&html);
    assert_eq!(html.matches("class=\"math-rendered\"").count(), 1, "{html}");
    assert!(html.contains("Figure 1. Caption"), "{html}");
    assert!(!html.contains("Private"));
    assert!(!html.contains("private"));
}

#[test]
fn copied_footnote_math_ids_are_checked_against_authored_ids_before_save() {
    let root = tempfile::tempdir().unwrap();
    let source = "= Talk\n\n== Slide\n\nFirst footnote:[latexmath:[x]].\n";
    write(root.path(), "talk.adoc", source);
    let helper = helper_bin();
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "valid",
            "--slides-helper",
            &helper,
        ],
    ));
    let html = fs::read_to_string(root.path().join("valid/index.html")).unwrap();
    let math_id = html
        .split("id=\"")
        .skip(1)
        .map(|part| part.split('"').next().unwrap())
        .find(|id| id.starts_with("slides-body-s2-footnote-1-body-m0-i"))
        .unwrap();
    write(
        root.path(),
        "talk.adoc",
        &format!("{source}\n[#{math_id}]\n--\nAuthored target.\n--\n"),
    );
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "failed",
            "--slides-helper",
            &helper,
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("slides-generated-id-collision"), "{stderr}");
    assert!(stderr.contains(math_id), "{stderr}");
    assert!(!root.path().join("failed").exists());
}

#[test]
fn authored_anchor_definitions_inside_footnotes_fail_before_helper_or_data_acquisition() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nFirst footnote:shared[anchor:inside[] latexmath:[x]].\n\n== Again\n\nAgain footnote:shared[].\n",
    );
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "dist",
            "--slides-helper",
            "/missing/helper",
            "--math-macros",
            "missing.json",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("slides-footnote-anchor-unsupported"),
        "{stderr}"
    );
    assert!(stderr.contains("talk.adoc:5:"), "{stderr}");
    assert!(!stderr.contains("missing.json"), "{stderr}");
    assert!(!root.path().join("dist").exists());
}

#[test]
fn presenter_notes_cannot_reuse_body_footnotes_and_public_output_excludes_the_reference() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\nBody footnote:shared[Public detail].\n\n[.notes]\n--\nNotes footnote:shared[].\n--\n",
    );
    success(&convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "public",
            "--slides-helper",
            "/missing/helper",
        ],
    ));
    let output = convert(
        root.path(),
        &[
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            "presenter",
            "--audience",
            "presenter",
            "--slides-helper",
            "/missing/helper",
        ],
    );
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("slides-footnote-outside-scope"), "{stderr}");
    assert!(!stderr.contains("slides-helper-not-found"), "{stderr}");
    assert!(!root.path().join("presenter").exists());
}

#[test]
fn numbered_or_labeled_footnote_math_is_rejected_at_its_included_source() {
    let root = tempfile::tempdir().unwrap();
    let helper = helper_bin();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n:eqnums:\n\n== Slide\n\ninclude::part.adoc[]\n",
    );
    for tex in [
        r"x\label{inside}",
        r"\begin{equation}x\end{equation}",
        r"\begin{equation}x\tag{A}\end{equation}",
        r"\newcommand{\named}{x\label{hidden}}\named",
    ] {
        write(
            root.path(),
            "part.adoc",
            &format!("A footnote:[latexmath:[{tex}]].\n"),
        );
        let output = convert(
            root.path(),
            &[
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
                "--slides-helper",
                &helper,
            ],
        );
        assert!(!output.status.success(), "{tex}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("footnote-equation-numbering"),
            "{tex}: {stderr}"
        );
        assert!(stderr.contains("part.adoc:1:"), "{stderr}");
        assert!(!root.path().join("dist").exists());
    }
}

fn managed_slide_fixture(root: &Path, metadata: Option<&str>, notes_plugin: bool) {
    use adocweave_core::NeverCancel;
    use adocweave_project::{BundleFile, BundleMediaType, ProjectLimits, save_managed_bundle};
    // Resolve macOS /var symlinks and Windows short-name temporary paths,
    // matching the CLI's canonical working directory before calling the save API.
    let root = root.canonicalize().unwrap();
    let mut files = vec![BundleFile {
        path: "index.html".to_owned(),
        media_type: BundleMediaType::Html,
        bytes:
            b"<!doctype html><html><head><title>Slides</title></head><body>FIXTURE</body></html>"
                .to_vec(),
    }];
    if let Some(metadata) = metadata {
        files.push(BundleFile {
            path: "slides.json".to_owned(),
            media_type: BundleMediaType::Json,
            bytes: metadata.as_bytes().to_vec(),
        });
    }
    if notes_plugin {
        files.push(BundleFile {
            path: "assets/notes.js".to_owned(),
            media_type: BundleMediaType::JavaScript,
            bytes: b"/* fixture */".to_vec(),
        });
    }
    save_managed_bundle(
        &root.join("dist"),
        &[],
        &files,
        ProjectLimits::default(),
        &NeverCancel,
    )
    .unwrap();
}

#[test]
fn serve_rejects_missing_invalid_and_unsupported_slide_metadata_before_binding() {
    for (metadata, error) in [
        (None, "slide metadata is missing"),
        (
            Some(r#"{"schema_version":2,"audience":"public"}"#),
            "unsupported slide metadata version",
        ),
        (
            Some(r#"{"schema_version":1,"audience":"unknown"}"#),
            "invalid slide metadata",
        ),
        (Some(r#"{"schema_version":1}"#), "invalid slide metadata"),
        (Some("{invalid"), "invalid slide metadata"),
    ] {
        let root = tempfile::tempdir().unwrap();
        managed_slide_fixture(root.path(), metadata, true);
        let output = Command::new(env!("CARGO_BIN_EXE_adocweave"))
            .current_dir(root.path())
            .args(["serve", "dist", "--port", "0"])
            .output()
            .unwrap();
        assert!(!output.status.success(), "{metadata:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains(error), "{metadata:?}: {stderr}");
        assert!(!stderr.contains("AdocWeave slides:"), "{stderr}");
    }
}

#[test]
fn serve_uses_explicit_audience_instead_of_inferring_it_from_notes_plugin_files() {
    use std::io::{BufRead as _, Read as _, Write as _};
    use std::net::TcpStream;
    use std::process::Stdio;
    use std::time::Duration;
    struct Server(std::process::Child);
    impl Drop for Server {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    for (audience, notes_plugin) in [("public", true), ("presenter", false)] {
        let root = tempfile::tempdir().unwrap();
        managed_slide_fixture(
            root.path(),
            Some(&format!(
                r#"{{"schema_version":1,"audience":"{audience}"}}"#
            )),
            notes_plugin,
        );
        let mut child = Server(
            Command::new(env!("CARGO_BIN_EXE_adocweave"))
                .current_dir(root.path())
                .args(["serve", "dist", "--port", "0"])
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut message = String::new();
        std::io::BufReader::new(child.0.stderr.take().unwrap())
            .read_line(&mut message)
            .unwrap();
        let address = message
            .trim()
            .strip_prefix("AdocWeave slides: http://")
            .and_then(|url| url.strip_suffix('/'))
            .unwrap_or_else(|| panic!("server did not start: {message}"));
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(format!("GET / HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes())
            .unwrap();
        let mut reader = std::io::BufReader::new(stream);
        let mut response = String::new();
        while !response.ends_with("\r\n\r\n") {
            let received = reader
                .read_line(&mut response)
                .unwrap_or_else(|error| panic!("HTTP headers: {error}; received {response:?}"));
            assert!(received > 0, "incomplete HTTP headers: {response:?}");
        }
        let length = response
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .expect("Content-Length")
            .parse::<usize>()
            .unwrap();
        // HTTP frames this response by length; TCP EOF is not part of the payload.
        let mut body = vec![0; length];
        reader
            .read_exact(&mut body)
            .unwrap_or_else(|error| panic!("HTTP body: {error}; headers {response:?}"));
        response.push_str(&String::from_utf8(body).unwrap());
        assert!(response.starts_with("HTTP/1.1 200"), "{response}");
        assert!(response.contains("FIXTURE"));
        assert_eq!(
            response.contains("script-src 'self' 'sha256-"),
            audience == "presenter",
            "{response}"
        );
        assert!(!response.contains("adocweave-preview-generation"));
    }
}

#[test]
fn csl_defaults_allow_independent_overrides_and_preserve_explicit_style_and_locale() {
    let root = tempfile::tempdir().unwrap();
    let helper = helper_bin();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\ncite:[work,locator=7,label=page].\n",
    );
    write(
        root.path(),
        "references.json",
        r#"[{"id":"work","type":"book","title":"Default bibliography work","author":[{"family":"Researcher","given":"Ada"}],"issued":{"date-parts":[[2024]]}}]"#,
    );
    write(
        root.path(),
        "style.csl",
        r#"<style xmlns="http://purl.org/net/xbiblio/csl" version="1.0" class="in-text" default-locale="en-US"><info><title>Override test</title><id>urn:adocweave:test:override</id></info><citation><layout><text value="CUSTOM_STYLE "/><text term="page" form="short"/><text variable="locator" prefix=" "/></layout></citation><bibliography><layout><text variable="title"/></layout></bibliography></style>"#,
    );
    write(
        root.path(),
        "locale.xml",
        &include_str!("../assets/slides/locale-en-US.xml")
            .replace("xml:lang=\"en-US\"", "xml:lang=\"ja-JP\"")
            .replace("<single>p.</single>", "<single>CUSTOM_PAGE</single>"),
    );
    for (style, locale, directory) in [
        (false, false, "default"),
        (true, false, "style"),
        (false, true, "locale"),
        (true, true, "both"),
    ] {
        let mut args = vec![
            "talk.adoc",
            "--to",
            "revealjs",
            "--output",
            directory,
            "--slides-helper",
            &helper,
            "--bibliography",
            "references.json",
        ];
        if style {
            args.extend(["--csl-style", "style.csl"]);
        }
        if locale {
            args.extend(["--csl-locale", "locale.xml"]);
        }
        success(&convert(root.path(), &args));
        let html = fs::read_to_string(root.path().join(directory).join("index.html")).unwrap();
        assert!(
            html.contains("Default bibliography work"),
            "{directory}: {html}"
        );
        assert_eq!(html.contains("CUSTOM_STYLE"), style, "{directory}: {html}");
        assert_eq!(html.contains("CUSTOM_PAGE"), locale, "{directory}: {html}");
        assert!(html.contains("assets/theme.css"));
        assert!(html.contains("assets/content.css"));
        check_fragment_targets(&html);
    }
}

#[test]
fn csl_explicit_missing_or_invalid_overrides_do_not_fall_back_to_defaults() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Talk\n\n== Slide\n\ncite:[work].\n",
    );
    write(
        root.path(),
        "references.json",
        r#"[{"id":"work","title":"Work"}]"#,
    );
    write(root.path(), "invalid.xml", "<invalid");
    for option in ["--csl-style", "--csl-locale"] {
        for path in ["missing.xml", "invalid.xml"] {
            let output = convert(
                root.path(),
                &[
                    "talk.adoc",
                    "--to",
                    "revealjs",
                    "--output",
                    "dist",
                    "--bibliography",
                    "references.json",
                    option,
                    path,
                    "--slides-helper",
                    "/missing/helper",
                ],
            );
            assert!(!output.status.success(), "{option} {path}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(path), "{stderr}");
            assert!(!stderr.contains("slides-helper-not-found"), "{stderr}");
            assert!(!root.path().join("dist").exists());
        }
        let output = convert(
            root.path(),
            &[
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
                option,
                "missing.xml",
                "--slides-helper",
                "/missing/helper",
            ],
        );
        assert!(!output.status.success());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("visible slide citations require --bibliography FILE"),
            "{stderr}"
        );
        assert!(!root.path().join("dist").exists());
    }
}

#[cfg(unix)]
#[test]
fn convert_interrupts_reap_helper_process_groups_before_exiting() {
    use std::os::unix::{fs::PermissionsExt as _, process::CommandExt as _};
    use std::time::{Duration, Instant};
    struct Groups(Vec<i32>);
    impl Drop for Groups {
        fn drop(&mut self) {
            for &group in &self.0 {
                // SAFETY: these groups belong only to processes started by this test.
                unsafe {
                    libc::kill(-group, libc::SIGKILL);
                }
            }
        }
    }
    fn running(pid: i32) -> bool {
        let output = Command::new("ps")
            .args(["-o", "stat=", "-p", &pid.to_string()])
            .output()
            .unwrap();
        output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .trim()
                .chars()
                .next()
                .is_some_and(|state| state != 'Z')
    }
    for signal in [libc::SIGINT, libc::SIGTERM] {
        let root = tempfile::tempdir().unwrap();
        write(
            root.path(),
            "talk.adoc",
            "= Talk\n\n== Slide\n\nlatexmath:[x].\n",
        );
        write(
            root.path(),
            "helper",
            "#!/bin/sh\nsleep 60 &\nchild=$!\nprintf '%s %s\\n' \"$$\" \"$child\" > \"$HELPER_PIDS\"\nwait\n",
        );
        let helper = root.path().join("helper");
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        let pids = root.path().join("pids");
        let mut child = Command::new(env!("CARGO_BIN_EXE_adocweave"))
            .current_dir(root.path())
            .args([
                "convert",
                "talk.adoc",
                "--to",
                "revealjs",
                "--output",
                "dist",
                "--slides-helper",
            ])
            .arg(&helper)
            .env("HELPER_PIDS", &pids)
            .process_group(0)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut groups = Groups(vec![child.id() as i32]);
        let deadline = Instant::now() + Duration::from_secs(10);
        let processes = loop {
            if let Ok(text) = fs::read_to_string(&pids) {
                let ids = text
                    .split_whitespace()
                    .map(|id| id.parse::<i32>().unwrap())
                    .collect::<Vec<_>>();
                if ids.len() == 2 {
                    break ids;
                }
            }
            assert!(Instant::now() < deadline, "helper did not start");
            assert!(
                child.try_wait().unwrap().is_none(),
                "convert exited before helper startup"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        groups.0.push(processes[0]);
        // SAFETY: the child is live in its own group, emulating a terminal signal.
        assert_eq!(unsafe { libc::kill(-(child.id() as i32), signal) }, 0);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "convert did not finish cancellation"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(!status.success());
        assert!(
            status.code().is_some(),
            "convert must handle the signal and run cleanup"
        );
        for pid in processes {
            while running(pid) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(
                !running(pid),
                "helper process {pid} survived signal {signal}"
            );
        }
        assert!(!root.path().join("dist").exists());
        groups.0.clear();
    }
}

#[cfg(unix)]
#[test]
fn single_file_blocked_stdout_remains_interruptible_after_generation() {
    use std::os::fd::AsRawFd as _;
    use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
    use std::time::{Duration, Instant};

    struct Child(std::process::Child);
    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        &format!(
            "= Talk\n\n== Slide\n\n{}\n",
            "Visible body.\n".repeat(100_000)
        ),
    );
    for signal in [libc::SIGINT, libc::SIGTERM] {
        let mut child = Child(
            Command::new(env!("CARGO_BIN_EXE_adocweave"))
                .current_dir(root.path())
                .args([
                    "convert",
                    "talk.adoc",
                    "--no-config",
                    "--to",
                    "revealjs",
                    "--single-file",
                ])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .process_group(0)
                .spawn()
                .unwrap(),
        );
        let mut readable = libc::pollfd {
            fd: child.0.stdout.as_ref().unwrap().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: this descriptor belongs to the live child's retained pipe.
        assert_eq!(unsafe { libc::poll(&mut readable, 1, 15_000) }, 1);
        assert_ne!(
            readable.revents & libc::POLLIN,
            0,
            "generation produced no HTML"
        );
        // Keep the read end open without draining it. The HTML exceeds pipe
        // capacity, so the writer cannot complete before receiving the signal.
        std::thread::sleep(Duration::from_millis(100));
        assert!(child.0.try_wait().unwrap().is_none());
        // SAFETY: the live child owns its dedicated process group.
        assert_eq!(unsafe { libc::kill(-(child.0.id() as i32), signal) }, 0);
        let deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.0.try_wait().unwrap() {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "signal {signal} did not interrupt blocked stdout"
            );
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(status.signal(), Some(signal));
    }
}

#[cfg(unix)]
#[test]
fn convert_stdin_wait_remains_interruptible_before_helper_startup() {
    use std::io::Write as _;
    use std::os::unix::process::{CommandExt as _, ExitStatusExt as _};
    use std::time::{Duration, Instant};
    let root = tempfile::tempdir().unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_adocweave"))
        .current_dir(root.path())
        .args(["convert", "-", "--to", "revealjs", "--output", "dist"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"= Waiting for more input\n")
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(child.try_wait().unwrap().is_none());
    // SAFETY: the child is live in the dedicated group created above.
    assert_eq!(unsafe { libc::kill(-(child.id() as i32), libc::SIGINT) }, 0);
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("SIGINT did not interrupt stdin acquisition");
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.signal(), Some(libc::SIGINT));
    assert!(!root.path().join("dist").exists());
}

#[test]
fn single_file_uses_checked_images_in_every_position_and_rejects_unsafe_sources() {
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "talk.adoc",
        "= Title\n\n== One\n\nimage::same.svg[First]\n\n== Two\n\nAn image:same.svg[Inline].\n",
    );
    write(root.path(), "same.svg", SVG);
    let args = [
        "--no-config",
        "talk.adoc",
        "--to",
        "revealjs",
        "--single-file",
    ];
    let output = convert(root.path(), &args);
    success(&output);
    let html = String::from_utf8(output.stdout).unwrap();
    assert_eq!(html.matches("src=\"data:image/svg+xml;base64,").count(), 2);
    assert!(!html.contains("same.svg"));
    write(
        root.path(),
        "same.svg",
        r#"<svg xmlns="http://www.w3.org/2000/svg"><script>bad()</script></svg>"#,
    );
    let rejected = convert(root.path(), &args);
    assert!(!rejected.status.success());
    assert!(rejected.stdout.is_empty());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("slides-unsafe-svg"));
}

#[test]
fn repeated_images_cannot_exceed_the_single_file_budget() {
    let root = tempfile::tempdir().unwrap();
    let mut png = vec![0; 1024 * 1024];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    fs::write(root.path().join("same.png"), png).unwrap();
    let images = "image::same.png[Repeated]\n\n".repeat(40);
    write(
        root.path(),
        "talk.adoc",
        &format!("= Title\n\n== Slide\n\n{images}"),
    );
    let output = convert(
        root.path(),
        &[
            "--no-config",
            "talk.adoc",
            "--to",
            "revealjs",
            "--single-file",
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("output bytes limit exceeded"));
}

fn check(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_adocweave"))
        .current_dir(root)
        .env("ADOCWEAVE_SLIDES_HELPER", root.join("missing-helper"))
        .arg("check")
        .args(args)
        .output()
        .expect("check")
}

const MISPLACED_COLUMNS: &str = "[.columns]\n--\n[.column]\n---\nA\n---\n--\n";

#[test]
fn check_slide_structure_matches_conversion_in_all_formats() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let text = format!("= T\n\n== 3列にしたい\n\n{MISPLACED_COLUMNS}");
    write(root, "t.adoc", &text);
    let ordinary = check(root, &["t.adoc"]);
    success(&ordinary);
    assert!(ordinary.stdout.is_empty());

    let converted = convert(root, &["t.adoc", "--to", "revealjs", "--single-file"]);
    assert_eq!(converted.status.code(), Some(1));
    let human = check(root, &["t.adoc", "--to", "revealjs", "--summary"]);
    assert_eq!(human.status.code(), Some(1));
    assert_eq!(human.stdout, converted.stderr);
    assert_eq!(
        String::from_utf8(human.stderr).unwrap(),
        "adocweave check: errors=2, warnings=0, information=0, hints=0\n"
    );
    let records = |format| {
        let output = check(
            root,
            &[
                "--to",
                "revealjs",
                "--format",
                format,
                "--fail-on",
                "never",
                "t.adoc",
            ],
        );
        success(&output);
        output.stdout
    };
    let github = String::from_utf8(records("github")).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&records("json")).unwrap();
    let sarif: serde_json::Value = serde_json::from_slice(&records("sarif")).unwrap();
    let results = &sarif["runs"][0]["results"];
    assert_eq!(json.as_array().unwrap().len(), 2);
    assert_eq!(results.as_array().unwrap().len(), 2);
    for (index, (line, code)) in [
        (6, "slides-misplaced-columns"),
        (8, "slides-misplaced-column"),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(github.contains(&format!(
            "::error file=t.adoc,line={line},col=1,title={code}::"
        )));
        assert_eq!(json[index]["code"], code);
        assert_eq!(json[index]["sourceId"], "t.adoc");
        assert_eq!(json[index]["severity"], "error");
        let start: usize = text
            .split_inclusive('\n')
            .take(line - 1)
            .map(str::len)
            .sum();
        assert_eq!(json[index]["range"]["start"], start);
        assert_eq!(results[index]["level"], "error");
        assert_eq!(results[index]["ruleId"], code);
        let location = &results[index]["locations"][0]["physicalLocation"];
        assert_eq!(location["artifactLocation"]["uri"], "t.adoc");
        assert_eq!(location["region"]["startLine"], line);
        assert_eq!(location["region"]["startColumn"], 1);
    }
}

#[test]
fn check_slide_header_maps_and_deduplicates_included_errors() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "talk.adoc",
        "= T\n:adocweave-target: revealjs\n\n== Page\n\ninclude::part.adoc[]\n\ninclude::part.adoc[]\n",
    );
    write(root, "part.adoc", MISPLACED_COLUMNS);
    let implicit = check(root, &["talk.adoc"]);
    let explicit = check(root, &["--to", "revealjs", "talk.adoc", "part.adoc"]);
    assert_eq!(implicit.status.code(), Some(1));
    assert_eq!(explicit.status.code(), Some(1));
    let report = String::from_utf8(implicit.stdout).unwrap();
    assert_eq!(report.lines().count(), 2, "{report}");
    assert!(report.contains("part.adoc:2:1: error[slides-misplaced-columns]"));
    assert!(report.contains("part.adoc:4:1: error[slides-misplaced-column]"));
    assert_eq!(
        String::from_utf8(explicit.stdout).unwrap().lines().count(),
        2
    );
}

#[test]
fn check_slide_selection_is_explicit_and_needs_no_assets_or_helper() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    write(
        root,
        "talk.adoc",
        "= T\n:adocweave-target: revealjs\n\n== Page\n\nlatexmath:[x^2]\n\nimage::missing.png[Diagram]\n",
    );
    success(&check(root, &["talk.adoc"]));
    write(
        root,
        "talk.adoc",
        "= T\n:slides-aspect-ratio: invalid\n\n== Page\n\n:adocweave-target: revealjs\n\n:slides-aspect-ratio: 3:2\n",
    );
    success(&check(root, &["talk.adoc"]));
    let checked = check(root, &["--to", "revealjs", "talk.adoc"]);
    assert_eq!(checked.status.code(), Some(1));
    let report = String::from_utf8(checked.stdout).unwrap();
    assert!(
        report.contains("talk.adoc:2:1: error[slides-invalid-aspect-ratio]"),
        "{report}"
    );
    assert!(
        report.contains("talk.adoc:8:1: error[slides-misplaced-aspect-ratio]"),
        "{report}"
    );
    write(root, "empty.adoc", "");
    let empty = check(root, &["--to", "revealjs", "empty.adoc"]);
    assert_eq!(empty.status.code(), Some(1));
    assert!(
        String::from_utf8(empty.stdout)
            .unwrap()
            .contains("empty.adoc:1:1: error[slides-empty-deck]")
    );
}

#[test]
fn slide_diagnostics_keep_output_checks_and_respect_disabled_local_reference_lint() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "talk.adoc",
        "= Talk\n\n== Slide\n\n<<missing>> footnote:[<<inside>>] link:javascript:alert(1)[unsafe]\n",
    );
    for enabled in [true, false] {
        let config = serde_json::json!({
            "schemaVersion":3,
            "settings":{"lint":{"rules":{"unresolved-cross-reference":{"enabled":enabled}}}}
        });
        write(root, ".adocweave.json", &config.to_string());
        let output = convert(root, &["talk.adoc", "--to", "revealjs", "--single-file"]);
        success(&output);
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert_eq!(
            stderr.matches("[unresolved-cross-reference]").count(),
            if enabled { 2 } else { 1 },
            "{stderr}"
        );
        assert_eq!(
            stderr.matches("[invalid-url-scheme]").count(),
            2,
            "{stderr}"
        );
        assert!(
            stderr.contains("configured policy") && stderr.contains("render policy"),
            "{stderr}"
        );
    }
}
