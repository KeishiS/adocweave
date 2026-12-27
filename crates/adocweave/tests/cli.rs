use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

fn adocweave() -> Command {
    Command::new(env!("CARGO_BIN_EXE_adocweave"))
}

fn run_with_stdin(arguments: &[&str], input: &[u8]) -> Output {
    let mut child = adocweave()
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the adocweave binary should start");

    child
        .stdin
        .take()
        .expect("stdin should be piped")
        .write_all(input)
        .expect("test input should be writable");

    child
        .wait_with_output()
        .expect("the adocweave binary should exit")
}

/// Reads the address `preview` bound, from the line it prints on startup.
///
/// Choosing a port by binding one, closing it and handing the number to
/// `preview` leaves a gap in which any other process can take that port, and
/// the test then fails for a reason that has nothing to do with what it checks.
/// Passing `--port 0` closes the gap: the operating system assigns the port to
/// `preview` itself, which never releases it, and reports which one it got.
#[cfg(unix)]
fn preview_address(stderr: &mut std::process::ChildStderr) -> std::net::SocketAddr {
    use std::io::{BufRead, BufReader};

    let mut line = String::new();
    BufReader::new(stderr)
        .read_line(&mut line)
        .expect("preview startup line");
    let address = line
        .trim()
        .strip_prefix("AdocWeave preview: http://")
        .and_then(|rest| rest.strip_suffix('/'))
        .unwrap_or_else(|| panic!("unexpected preview startup line: {line:?}"));
    address.parse().expect("preview address")
}

#[cfg(unix)]
fn try_preview_get(address: std::net::SocketAddr, path: &str) -> Option<String> {
    use std::io::Read;
    use std::net::TcpStream;
    use std::time::Duration;

    for _ in 0..200 {
        if let Ok(mut stream) = TcpStream::connect(address)
            && write!(stream, "GET {path} HTTP/1.1\r\nHost: {address}\r\n\r\n").is_ok()
        {
            let mut response = String::new();
            if stream.read_to_string(&mut response).is_ok() {
                return Some(response);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

#[cfg(unix)]
fn preview_get(address: std::net::SocketAddr, path: &str) -> String {
    try_preview_get(address, path).expect("preview response timed out")
}

#[cfg(unix)]
fn preview_wait_contains(address: std::net::SocketAddr, path: &str, expected: &str) -> String {
    use std::time::Duration;

    for _ in 0..300 {
        let response = preview_get(address, path);
        if response.contains(expected) {
            return response;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("preview response at {path} did not contain {expected:?}");
}

#[cfg(unix)]
fn stop_preview(child: &mut std::process::Child) {
    use std::os::unix::process::ExitStatusExt;

    // SAFETY: the child PID is live and SIGTERM has no pointer arguments.
    assert_eq!(
        unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGTERM) },
        0
    );
    let status = child.wait().expect("preview exit");
    assert!(status.success(), "{:?}", status.signal());
}

#[test]
fn configured_resource_limit_rejects_root_before_processing() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":1,"maxTotalBytes":4,"maxResourceBytes":4}}}"#,
    )
    .expect("configuration");
    std::fs::write(root.path().join("document.adoc"), "12345").expect("document");

    let output = adocweave()
        .current_dir(root.path())
        .args(["check", "document.adoc"])
        .output()
        .expect("command");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("total byte limit"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn each_kind_of_failure_reports_its_own_exit_code() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("clean.adoc"), "= Title\n\ntext\n").expect("clean document");
    std::fs::write(root.path().join("broken.adoc"), "= Title\n\n<<missing>>\n")
        .expect("document with a diagnostic");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":1,"maxTotalBytes":4,"maxResourceBytes":4}}}"#,
    )
    .expect("configuration");
    let run = |arguments: &[&str]| {
        adocweave()
            .current_dir(root.path())
            .args(arguments)
            .output()
            .expect("command")
            .status
            .code()
    };

    // 0: the work finished and nothing reached the failure threshold.
    assert_eq!(run(&["check", "--no-config", "clean.adoc"]), Some(0));
    // 1: diagnostics reached the threshold.
    assert_eq!(
        run(&[
            "check",
            "--no-config",
            "--fail-on",
            "warning",
            "broken.adoc"
        ]),
        Some(1)
    );
    // 2: the command cannot be acted on as written.
    assert_eq!(run(&["not-a-command"]), Some(2));
    assert_eq!(
        run(&["check", "--no-config", "--fail-on", "bogus", "clean.adoc"]),
        Some(2)
    );
    // 3: a file could not be read.
    assert_eq!(run(&["check", "--no-config", "absent.adoc"]), Some(3));
    // 4: a configured limit stopped the work.
    assert_eq!(run(&["check", "clean.adoc"]), Some(4));
}

#[test]
fn configured_stylesheet_limit_uses_the_limit_exit_code() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("document.adoc"), "x\n").expect("document");
    std::fs::write(root.path().join("large.css"), "0123456789").expect("stylesheet");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":2,"maxTotalBytes":64,"maxResourceBytes":4},"stylesheetFiles":["large.css"]}}"#,
    )
    .expect("configuration");

    let output = adocweave()
        .current_dir(root.path())
        .args(["convert", "--complete", "document.adoc"])
        .output()
        .expect("command");

    assert_eq!(output.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("single-resource byte limit exceeded"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn only_a_misused_command_is_pointed_at_the_help_text() {
    let root = tempfile::tempdir().expect("root");
    let stderr = |arguments: &[&str]| {
        String::from_utf8_lossy(
            &adocweave()
                .current_dir(root.path())
                .args(arguments)
                .output()
                .expect("command")
                .stderr,
        )
        .into_owned()
    };

    assert!(stderr(&["not-a-command"]).contains("--help"));
    // A missing file is not a misuse of the command, so the help text would not
    // tell the caller anything about it.
    assert!(!stderr(&["check", "--no-config", "absent.adoc"]).contains("--help"));
}

#[test]
fn configured_resource_limit_bounds_standard_input_while_reading() {
    let root = tempfile::tempdir().expect("root");
    let config = root.path().join(".adocweave.json");
    std::fs::write(
        &config,
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":1,"maxTotalBytes":4,"maxResourceBytes":4}}}"#,
    )
    .expect("configuration");
    let mut child = adocweave()
        .current_dir(root.path())
        .args(["check", "--config", ".adocweave.json", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("command");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"12345")
        .expect("input");
    let output = child.wait_with_output().expect("output");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("single-resource byte limit"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn explicit_primary_parent_does_not_expand_include_root_authority() {
    let root = tempfile::tempdir().expect("root");
    let includes = root.path().join("includes");
    std::fs::create_dir(&includes).expect("include root");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"include":true,"roots":["includes"],"maxFiles":2,"maxTotalBytes":128,"maxResourceBytes":128}}}"#,
    )
    .expect("configuration");
    std::fs::write(
        root.path().join("document.adoc"),
        "include::includes/part.adoc[]\n",
    )
    .expect("primary");
    std::fs::write(includes.join("part.adoc"), "included\n").expect("include");
    std::fs::write(root.path().join("outside.adoc"), "outside\n").expect("outside");

    let accepted = adocweave()
        .current_dir(root.path())
        .args(["check", "document.adoc"])
        .output()
        .expect("authorized include");
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );

    std::fs::write(
        root.path().join("document.adoc"),
        "include::outside.adoc[]\n",
    )
    .expect("outside include request");
    let rejected = adocweave()
        .current_dir(root.path())
        .args(["check", "document.adoc"])
        .output()
        .expect("unauthorized include");
    assert_eq!(rejected.status.code(), Some(3));
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("outside"),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
}

#[test]
fn analysis_resource_count_includes_root_and_includes() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"include":true,"roots":["."],"maxFiles":1,"maxTotalBytes":64,"maxResourceBytes":64}}}"#,
    )
    .expect("configuration");
    std::fs::write(
        root.path().join("root.adoc"),
        include_bytes!("../../../fixtures/resource-limits/root-with-include.adoc"),
    )
    .expect("root document");
    std::fs::write(
        root.path().join("part.adoc"),
        include_bytes!("../../../fixtures/resource-limits/part.adoc"),
    )
    .expect("included document");

    for command in ["check", "convert", "format", "view", "symbols"] {
        let output = adocweave()
            .current_dir(root.path())
            .args([command, "root.adoc"])
            .output()
            .expect("command");
        assert_eq!(output.status.code(), Some(4), "{command}: {output:?}");
        assert!(output.stdout.is_empty(), "{command}: {output:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("file limit"),
            "{command}: {output:?}"
        );
    }
}

#[test]
fn multi_project_scan_applies_file_limits_per_resolved_scope() {
    const FILES_PER_PROJECT: usize = 6_000;

    let root = tempfile::tempdir().expect("root");
    for name in ["project-a", "project-b"] {
        let project = root.path().join(name);
        std::fs::create_dir(&project).expect("project directory");
        std::fs::write(
            project.join(".adocweave.json"),
            serde_json::json!({"schemaVersion": 3, "project": {"resources": {"maxFiles": FILES_PER_PROJECT, "maxTotalBytes": 1048576, "maxResourceBytes": 1024}}}).to_string(),
        )
        .expect("configuration");
        for index in 0..FILES_PER_PROJECT {
            std::fs::write(project.join(format!("{index:04}.adoc")), "").expect("document");
        }
    }

    let accepted = adocweave()
        .current_dir(root.path())
        .args(["format", "--check", "project-a", "project-b"])
        .output()
        .expect("two-project command");
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );

    std::fs::write(root.path().join("project-a/overflow.adoc"), "").expect("overflow document");
    let rejected = adocweave()
        .current_dir(root.path())
        .args(["format", "--check", "project-a", "project-b"])
        .output()
        .expect("over-limit command");
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr)
            .contains("filesystem resource count limit exceeded: 6000"),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
}

#[test]
fn multi_path_byte_budget_is_shared_only_within_the_resolved_project() {
    let root = tempfile::tempdir().expect("root");
    let same = root.path().join("same");
    std::fs::create_dir(&same).expect("same project");
    std::fs::write(
        same.join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":4,"maxTotalBytes":3,"maxResourceBytes":3}}}"#,
    )
    .expect("same config");
    std::fs::write(same.join("a.adoc"), "aa").expect("first");
    std::fs::write(same.join("b.adoc"), "bb").expect("second");

    let rejected = adocweave()
        .current_dir(root.path())
        .args(["format", "--check", "same/a.adoc", "same/b.adoc"])
        .output()
        .expect("same project");
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("total byte limit"),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );

    for name in ["one", "two"] {
        let project = root.path().join(name);
        std::fs::create_dir(&project).expect("project");
        std::fs::write(
            project.join(".adocweave.json"),
            r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":2,"maxTotalBytes":3,"maxResourceBytes":3}}}"#,
        )
        .expect("config");
        std::fs::write(project.join("document.adoc"), "xx").expect("document");
    }
    let accepted = adocweave()
        .current_dir(root.path())
        .args([
            "format",
            "--check",
            "one/document.adoc",
            "two/document.adoc",
        ])
        .output()
        .expect("separate projects");
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
}

#[test]
fn multi_path_include_budget_is_shared_only_within_the_resolved_project() {
    const FIRST_SOURCE: &str = "include::first-part.adoc[]\n";
    const SECOND_SOURCE: &str = "include::second-part.adoc[]\n";
    const PART: &str = "part\n";

    let root = tempfile::tempdir().expect("root");
    let same_files = root.path().join("same-files");
    std::fs::create_dir(&same_files).expect("file-limit project");
    std::fs::write(
        same_files.join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"include":true,"roots":["."],"maxFiles":3,"maxTotalBytes":1024,"maxResourceBytes":1024}}}"#,
    )
    .expect("file-limit config");
    std::fs::write(same_files.join("a.adoc"), FIRST_SOURCE).expect("first primary");
    std::fs::write(same_files.join("b.adoc"), SECOND_SOURCE).expect("second primary");
    std::fs::write(same_files.join("first-part.adoc"), PART).expect("first include");
    std::fs::write(same_files.join("second-part.adoc"), PART).expect("second include");

    let file_rejected = adocweave()
        .current_dir(root.path())
        .args([
            "format",
            "--check",
            "same-files/a.adoc",
            "same-files/b.adoc",
        ])
        .output()
        .expect("shared file budget");
    assert!(!file_rejected.status.success());
    assert!(
        String::from_utf8_lossy(&file_rejected.stderr).contains("file limit exceeded: 3"),
        "{}",
        String::from_utf8_lossy(&file_rejected.stderr)
    );

    let same_bytes = root.path().join("same-bytes");
    std::fs::create_dir(&same_bytes).expect("byte-limit project");
    let byte_limit = FIRST_SOURCE.len() + PART.len() + SECOND_SOURCE.len();
    std::fs::write(
        same_bytes.join(".adocweave.json"),
        serde_json::json!({"schemaVersion": 3, "project": {"resources": {"include": true, "roots": ["."], "maxFiles": 4, "maxTotalBytes": byte_limit, "maxResourceBytes": byte_limit}}}).to_string(),
    )
    .expect("byte-limit config");
    std::fs::write(same_bytes.join("a.adoc"), FIRST_SOURCE).expect("first primary");
    std::fs::write(same_bytes.join("b.adoc"), SECOND_SOURCE).expect("second primary");
    std::fs::write(same_bytes.join("first-part.adoc"), PART).expect("first include");
    std::fs::write(same_bytes.join("second-part.adoc"), PART).expect("second include");

    let byte_rejected = adocweave()
        .current_dir(root.path())
        .args([
            "format",
            "--check",
            "same-bytes/a.adoc",
            "same-bytes/b.adoc",
        ])
        .output()
        .expect("shared byte budget");
    assert!(!byte_rejected.status.success());
    assert!(
        String::from_utf8_lossy(&byte_rejected.stderr).contains("byte limit exceeded"),
        "{}",
        String::from_utf8_lossy(&byte_rejected.stderr)
    );

    const PROJECT_SOURCE: &str = "include::part.adoc[]\n";
    for name in ["one", "two"] {
        let project = root.path().join(name);
        std::fs::create_dir(&project).expect("independent project");
        let project_limit = PROJECT_SOURCE.len() + PART.len();
        std::fs::write(
            project.join(".adocweave.json"),
            serde_json::json!({"schemaVersion": 3, "project": {"resources": {"include": true, "roots": ["."], "maxFiles": 2, "maxTotalBytes": project_limit, "maxResourceBytes": project_limit}}}).to_string(),
        )
        .expect("independent config");
        std::fs::write(project.join("root.adoc"), PROJECT_SOURCE).expect("primary");
        std::fs::write(project.join("part.adoc"), PART).expect("include");
    }
    let accepted = adocweave()
        .current_dir(root.path())
        .args(["format", "--check", "one/root.adoc", "two/root.adoc"])
        .output()
        .expect("independent project budgets");
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
}

/// `--port 0` lets the operating system choose, and preview says which it got.
///
/// Without this a caller has to pick a free port by binding one and closing it,
/// which leaves a gap where another process can take that port. The tests here
/// rely on the reported address, so it is checked directly rather than only
/// through the tests that consume it.
#[cfg(unix)]
#[test]
fn preview_accepts_port_zero_and_reports_the_port_it_bound() {
    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("document.adoc");
    std::fs::write(&document, "= Chosen port\n").expect("document");
    let mut child = adocweave()
        .args([
            "preview",
            "--port",
            "0",
            document.to_str().expect("utf-8 path"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");

    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));
    assert_ne!(address.port(), 0, "the reported port must be the bound one");
    assert!(address.ip().is_loopback());
    assert!(preview_get(address, "/document").contains("Chosen port"));

    // SAFETY: the process was spawned above and has not been reaped.
    unsafe {
        libc::kill(
            i32::try_from(child.id()).expect("preview process id"),
            libc::SIGTERM,
        );
    }
    child.wait().expect("reap preview");
}

#[cfg(unix)]
#[test]
fn preview_sigterm_exits_cleanly_and_releases_the_listener() {
    use std::net::TcpListener;

    let directory = tempfile::tempdir().expect("tempdir");
    let document = directory.path().join("document.adoc");
    std::fs::write(&document, "= SIGTERM readiness marker\n").expect("document");
    let mut child = adocweave()
        .args([
            "preview",
            "--port",
            "0",
            document.to_str().expect("utf-8 path"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));
    let Some(response) = try_preview_get(address, "/document") else {
        let status = child.try_wait().expect("preview status");
        if status.is_none() {
            child.kill().expect("stop unready preview");
            child.wait().expect("reap unready preview");
        }
        panic!("preview did not become ready before SIGTERM; process status: {status:?}");
    };
    if !response.starts_with("HTTP/1.1 200 OK\r\n")
        || !response.contains("SIGTERM readiness marker")
    {
        child.kill().expect("stop unexpected preview");
        child.wait().expect("reap unexpected preview");
        panic!("preview returned an unexpected readiness response: {response}");
    }
    stop_preview(&mut child);
    TcpListener::bind(address).expect("listener released");
}

#[cfg(unix)]
#[test]
fn preview_never_serves_an_include_through_an_outside_root_symlink() {
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    let root = tempfile::tempdir().expect("root");
    let outside = tempfile::tempdir().expect("outside");
    let include_dir = root.path().join("parts");
    std::fs::create_dir(&include_dir).expect("parts");
    std::fs::write(
        root.path().join("document.adoc"),
        "include::parts/part.adoc[]\n",
    )
    .expect("document");
    std::fs::write(include_dir.join("part.adoc"), "SAFE_ONE\n").expect("safe include");
    std::fs::write(outside.path().join("part.adoc"), "EXTERNAL_SECRET_BODY\n").expect("secret");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--include",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("SAFE_ONE"));
    std::fs::rename(&include_dir, root.path().join("parts-safe")).expect("move safe directory");
    symlink(outside.path(), &include_dir).expect("outside symlink");
    for _ in 0..200 {
        let response = preview_get(address, "/document");
        assert!(!response.contains("EXTERNAL_SECRET_BODY"));
        if preview_get(address, "/events").contains("\"generation\":2") {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::fs::remove_file(&include_dir).expect("remove symlink");
    std::fs::rename(root.path().join("parts-safe"), &include_dir).expect("restore safe directory");
    std::fs::write(include_dir.join("part.adoc"), "SAFE_TWO\n").expect("update safe include");
    for _ in 0..200 {
        let response = preview_get(address, "/document");
        assert!(!response.contains("EXTERNAL_SECRET_BODY"));
        if response.contains("SAFE_TWO") {
            stop_preview(&mut child);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_preview(&mut child);
    panic!("preview did not recover after restoring the safe directory");
}

#[cfg(unix)]
#[test]
fn preview_rebuilds_when_an_existing_include_symlink_is_retargeted() {
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("document.adoc"), "include::alias.adoc[]\n").expect("document");
    std::fs::write(root.path().join("first.adoc"), "FIRST_BODY\n").expect("first include");
    std::fs::write(root.path().join("second.adoc"), "SECOND_BODY\n").expect("second include");
    let alias = root.path().join("alias.adoc");
    symlink("first.adoc", &alias).expect("initial include symlink");

    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--include",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));
    assert!(preview_get(address, "/document").contains("FIRST_BODY"));

    std::fs::remove_file(&alias).expect("remove initial symlink");
    symlink("second.adoc", &alias).expect("retarget include symlink");
    for _ in 0..200 {
        let response = preview_get(address, "/document");
        if response.contains("SECOND_BODY") {
            assert!(!response.contains("FIRST_BODY"));
            stop_preview(&mut child);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_preview(&mut child);
    panic!("preview did not rebuild after retargeting the include symlink");
}

#[cfg(unix)]
#[test]
fn preview_recovers_after_a_symlinked_primary_is_replaced_with_a_file() {
    use std::os::unix::fs::symlink;
    use std::time::Duration;

    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("real.adoc"), "SYMLINKED_BODY\n").expect("real document");
    let document = root.path().join("document.adoc");
    symlink("real.adoc", &document).expect("document symlink");

    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));
    let initial = preview_get(address, "/document");
    assert!(initial.contains("Preview error"));
    assert!(!initial.contains("SYMLINKED_BODY"));

    std::fs::remove_file(&document).expect("remove document symlink");
    std::fs::write(&document, "RECOVERED_BODY\n").expect("replacement document");
    for _ in 0..200 {
        let response = preview_get(address, "/document");
        if response.contains("RECOVERED_BODY") {
            stop_preview(&mut child);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_preview(&mut child);
    panic!("preview did not recover after replacing the primary symlink");
}

#[cfg(unix)]
#[test]
fn preview_non_privileged_child_recovers_after_include_permission_returns() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    use std::time::Duration;

    let running_as_root = unsafe { libc::geteuid() } == 0;
    let root = tempfile::tempdir().expect("root");
    let document = root.path().join("document.adoc");
    let dependency = root.path().join("part.adoc");
    std::fs::write(&document, "include::part.adoc[]\n").expect("document");
    std::fs::write(&dependency, "VISIBLE_ONE\n").expect("include");
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755))
        .expect("root mode");
    std::fs::set_permissions(&document, std::fs::Permissions::from_mode(0o644))
        .expect("document mode");
    std::fs::set_permissions(&dependency, std::fs::Permissions::from_mode(0o644))
        .expect("include mode");
    let mut command = adocweave();
    command
        .current_dir(root.path())
        .args([
            "preview",
            "--include",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    if running_as_root {
        // SAFETY: this runs in the forked child before exec and only drops privileges.
        unsafe {
            command.pre_exec(|| {
                if libc::setgid(65534) != 0 || libc::setuid(65534) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }
    let mut child = command.spawn().expect("non-privileged preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("VISIBLE_ONE"));
    std::fs::set_permissions(&dependency, std::fs::Permissions::from_mode(0o000)).expect("deny");
    let mut denied_generation = None;
    for _ in 0..200 {
        let response = preview_get(address, "/events");
        let (_, body) = response.split_once("\r\n\r\n").expect("HTTP response");
        let event: serde_json::Value = serde_json::from_str(body).expect("preview event");
        if event["diagnostics"].to_string().contains("permission") {
            denied_generation = event["generation"].as_u64();
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let denied_generation = denied_generation.expect("permission diagnostic remains served");
    assert!(child.try_wait().expect("child state").is_none());

    std::fs::set_permissions(&dependency, std::fs::Permissions::from_mode(0o644)).expect("restore");
    std::fs::write(&dependency, "VISIBLE_TWO\n").expect("update restored include");
    for _ in 0..200 {
        let document = preview_get(address, "/document");
        let response = preview_get(address, "/events");
        let (_, body) = response.split_once("\r\n\r\n").expect("HTTP response");
        let event: serde_json::Value = serde_json::from_str(body).expect("preview event");
        let advanced = event["generation"]
            .as_u64()
            .is_some_and(|generation| generation > denied_generation);
        if advanced && document.contains("VISIBLE_TWO") {
            stop_preview(&mut child);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_preview(&mut child);
    panic!("preview did not recover after read access returned");
}

#[cfg(unix)]
#[test]
fn preview_serves_and_recovers_from_an_initial_css_read_failure() {
    use std::time::Duration;

    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("document.adoc"), "= Preview\n").expect("document");
    let css = root.path().join("preview.css");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--css",
            css.to_str().expect("css path"),
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("Preview error"));
    assert!(child.try_wait().expect("child state").is_none());
    std::fs::write(&css, "body { color: green; }\n").expect("create css");
    for _ in 0..200 {
        let response = preview_get(address, "/document");
        if response.contains("color: green") {
            stop_preview(&mut child);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_preview(&mut child);
    panic!("preview did not recover after the stylesheet became readable");
}

#[cfg(unix)]
#[test]
fn preview_serves_and_recovers_from_an_initial_include_read_failure() {
    use std::time::Duration;

    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("document.adoc"), "include::part.adoc[]\n").expect("document");
    let include = root.path().join("part.adoc");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--include",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    let initial_document = preview_get(address, "/document");
    assert!(
        initial_document.contains("Preview error"),
        "{initial_document}"
    );
    assert!(!initial_document.contains("RECOVERED_INCLUDE"));
    let diagnostics = preview_get(address, "/events");
    assert!(diagnostics.contains("part.adoc"), "{diagnostics}");
    assert!(child.try_wait().expect("child state").is_none());
    std::fs::write(&include, "RECOVERED_INCLUDE\n").expect("create include");
    for _ in 0..200 {
        if preview_get(address, "/document").contains("RECOVERED_INCLUDE") {
            stop_preview(&mut child);
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    stop_preview(&mut child);
    panic!("preview did not recover after the include became readable");
}

#[cfg(unix)]
#[test]
fn preview_recovers_after_an_invalid_configuration_is_fixed() {
    let root = tempfile::tempdir().expect("root");
    let config = root.path().join(".adocweave.json");
    std::fs::write(&config, "{invalid JSON\n").expect("invalid configuration");
    std::fs::write(root.path().join("document.adoc"), "= RECOVERED_CONFIG\n").expect("document");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("Preview error"));
    std::fs::write(&config, r#"{"schemaVersion":3}"#).expect("fixed configuration");
    preview_wait_contains(address, "/document", "RECOVERED_CONFIG");

    stop_preview(&mut child);
}

#[cfg(unix)]
#[test]
fn preview_recovers_after_a_configured_stylesheet_is_created() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"stylesheetFiles":["theme.css"]}}"#,
    )
    .expect("configuration");
    std::fs::write(root.path().join("document.adoc"), "= Preview\n").expect("document");
    let stylesheet = root.path().join("theme.css");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("Preview error"));
    std::fs::write(&stylesheet, "body { color: rebeccapurple; }\n").expect("stylesheet");
    preview_wait_contains(address, "/document", "rebeccapurple");

    stop_preview(&mut child);
}

#[cfg(unix)]
#[test]
fn preview_reloads_configuration_changes() {
    let root = tempfile::tempdir().expect("root");
    let config = root.path().join(".adocweave.json");
    std::fs::write(
        &config,
        r#"{"schemaVersion":3,"project":{"stylesheetUrls":["https://one.example/theme.css"]}}"#,
    )
    .expect("configuration");
    std::fs::write(root.path().join("document.adoc"), "= Preview\n").expect("document");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("one.example"));
    std::fs::write(
        &config,
        r#"{"schemaVersion":3,"project":{"stylesheetUrls":["https://two.example/theme.css"]}}"#,
    )
    .expect("updated configuration");
    let response = preview_wait_contains(address, "/document", "two.example");
    assert!(!response.contains("one.example"));

    stop_preview(&mut child);
}

#[cfg(unix)]
#[test]
fn preview_recovers_after_a_document_exceeds_then_returns_under_its_limit() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":8,"maxTotalBytes":4096,"maxResourceBytes":128}}}"#,
    )
    .expect("configuration");
    let document = root.path().join("document.adoc");
    std::fs::write(&document, "= BEFORE_LIMIT\n").expect("document");
    let mut child = adocweave()
        .current_dir(root.path())
        .args([
            "preview",
            "--debounce-ms",
            "10",
            "--port",
            "0",
            "document.adoc",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("preview");
    let address = preview_address(child.stderr.as_mut().expect("preview stderr"));

    assert!(preview_get(address, "/document").contains("BEFORE_LIMIT"));
    std::fs::write(&document, "x".repeat(256)).expect("oversized document");
    preview_wait_contains(address, "/document", "Preview error");
    std::fs::write(&document, "= AFTER_LIMIT\n").expect("recovered document");
    preview_wait_contains(address, "/document", "AFTER_LIMIT");

    stop_preview(&mut child);
}

#[test]
fn every_subcommand_displays_help() {
    for command in ["convert", "check", "format"] {
        let output = adocweave()
            .args([command, "--help"])
            .output()
            .expect("the adocweave binary should run");

        assert!(output.status.success(), "{command} --help should succeed");
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("Usage:"),
            "{command} --help should display usage"
        );
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn missing_command_displays_usage_and_fails() {
    let output = adocweave().output().expect("missing command");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage: adocweave"));
}

#[test]
fn allow_root_rejects_a_relative_path_that_leaves_the_filesystem_root() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-escaping-root-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(root.join("manual.adoc"), "= Title\n").expect("write document");

    // More parent components than the working directory has. A normalizer that ignores the
    // overflow widens the allowed directory all the way to the filesystem root.
    let escaping = "../".repeat(root.components().count() + 4);
    let output = adocweave()
        .current_dir(&root)
        .args(["convert", "--allow-root", &escaping, "manual.adoc"])
        .output()
        .expect("escaping allow-root");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("leaves the filesystem root"),
        "unexpected message: {stderr}"
    );

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn unknown_options_are_rejected_and_double_dash_accepts_hyphenated_paths() {
    let unknown_root = adocweave()
        .arg("--unknown")
        .output()
        .expect("unknown root option");
    assert_eq!(unknown_root.status.code(), Some(2));
    assert!(unknown_root.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&unknown_root.stderr).contains("unexpected argument '--unknown'")
    );

    let unknown = adocweave()
        .args(["check", "--unknown"])
        .output()
        .expect("unknown option");
    assert_eq!(unknown.status.code(), Some(2));
    assert!(unknown.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unexpected argument '--unknown'"));

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-double-dash-{unique}"));
    std::fs::create_dir(&root).expect("project");
    std::fs::write(root.join("-manual.adoc"), "text\n").expect("document");

    let rejected = adocweave()
        .current_dir(&root)
        .args(["check", "-manual.adoc"])
        .output()
        .expect("hyphenated path without delimiter");
    assert!(!rejected.status.success());

    let accepted = adocweave()
        .current_dir(&root)
        .args(["check", "--format", "json", "--", "-manual.adoc"])
        .output()
        .expect("hyphenated path after delimiter");
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    assert_eq!(accepted.stdout, b"[]");
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn invalid_argument_forms_use_the_standard_argument_error_exit() {
    for arguments in [
        &["unknown-command"][..],
        &["check", "--format", "xml"][..],
        &["check", "--diff", "document.adoc"][..],
        &["format", "--check", "--write", "document.adoc"][..],
        &["completion"][..],
        &["--json"][..],
    ] {
        let output = adocweave()
            .args(arguments)
            .output()
            .expect("invalid arguments");

        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert!(output.stdout.is_empty(), "{arguments:?}");
        assert!(!output.stderr.is_empty(), "{arguments:?}");
        assert!(output.stderr.is_ascii(), "{arguments:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("error:"),
            "{arguments:?}"
        );
    }
}

#[test]
fn public_help_paths_describe_every_command() {
    let mut root_help = None;
    for arguments in [&["--help"][..], &["-h"][..], &["help"][..]] {
        let output = adocweave().args(arguments).output().expect("root help");
        assert!(output.status.success(), "{arguments:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("Usage: adocweave"), "{arguments:?}");
        for command in [
            "convert",
            "view",
            "preview",
            "check",
            "format",
            "symbols",
            "rules",
            "config",
            "completion",
        ] {
            assert!(stdout.contains(command), "{arguments:?}: {command}");
        }
        assert!(output.stderr.is_empty(), "{arguments:?}");
        if let Some(expected) = &root_help {
            assert_eq!(&output.stdout, expected, "{arguments:?}");
        } else {
            root_help = Some(output.stdout);
        }
    }

    for (path, expected) in [
        (
            &["convert"][..],
            &[
                "[FILE]",
                "--complete",
                "--css <FILE>",
                "--css-url <URL>",
                "--include",
                "--no-include",
                "--stdin-base <DIR>",
                "--allow-root <DIR>",
                "--config <FILE>",
                "--no-config",
                "--color <WHEN>",
                "Example:",
            ][..],
        ),
        (
            &["view"][..],
            &[
                "[FILE]",
                "--width <COLUMNS>",
                "--pager <WHEN>",
                "--hyperlinks <WHEN>",
                "--theme <NAME>",
                "--include",
                "--no-include",
                "--stdin-base <DIR>",
                "--allow-root <DIR>",
                "--config <FILE>",
                "--no-config",
                "--color <WHEN>",
                "Examples:",
            ][..],
        ),
        (
            &["preview"][..],
            &[
                "<FILE>",
                "--bind <ADDRESS>",
                "--port <PORT>",
                "--debounce-ms <MILLISECONDS>",
                "--allow-external",
                "--css <FILE>",
                "--css-url <URL>",
                "--include",
                "--no-include",
                "--allow-root <DIR>",
                "--config <FILE>",
                "--no-config",
                "--color <WHEN>",
                "Security:",
                "authentication",
                "TLS",
                "Example:",
            ][..],
        ),
        (
            &["check"][..],
            &[
                "[FILE]...",
                "--format <FORMAT>",
                "human",
                "json",
                "github",
                "sarif",
                "--fail-on <LEVEL>",
                "error",
                "warning",
                "never",
                "--summary",
                "--fix",
                "--diff",
                "--enable-rule <CODE>",
                "--glob <PATTERN>",
                "--project-root <DIR>",
                "--include",
                "--no-include",
                "--stdin-base <DIR>",
                "--allow-root <DIR>",
                "--config <FILE>",
                "--no-config",
                "--color <WHEN>",
                "Examples:",
            ][..],
        ),
        (
            &["format"][..],
            &[
                "[FILE]...",
                "--check",
                "--write",
                "--diff",
                "--summary",
                "--glob <PATTERN>",
                "--include",
                "--no-include",
                "--stdin-base <DIR>",
                "--allow-root <DIR>",
                "--config <FILE>",
                "--no-config",
                "--color <WHEN>",
                "Examples:",
            ][..],
        ),
        (
            &["symbols"][..],
            &[
                "[FILE]",
                "--include",
                "--no-include",
                "--stdin-base <DIR>",
                "--allow-root <DIR>",
                "--config <FILE>",
                "--no-config",
                "--color <WHEN>",
                "Example:",
            ][..],
        ),
        (
            &["rules"][..],
            &["--format <FORMAT>", "human", "json", "Examples:"][..],
        ),
        (
            &["config", "show"][..],
            &["--config <FILE>", "--no-config", "Example:"][..],
        ),
        (
            &["completion"][..],
            &["<SHELL>", "bash", "zsh", "fish", "powershell", "Example:"][..],
        ),
    ] {
        let output = adocweave()
            .args(path.iter().copied().chain(["--help"]))
            .output()
            .expect("command help");
        assert!(output.status.success(), "{path:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            stdout.contains(&format!("Usage: adocweave {}", path.join(" "))),
            "{path:?}"
        );
        assert!(stdout.contains("-h, --help"), "{path:?}");
        for item in expected {
            assert!(stdout.contains(item), "{path:?}: {item}");
        }
        assert!(output.stderr.is_empty(), "{path:?}");

        for help_arguments in [
            path.iter().copied().chain(["-h"]).collect::<Vec<_>>(),
            std::iter::once("help")
                .chain(path.iter().copied())
                .collect::<Vec<_>>(),
        ] {
            let equivalent = adocweave()
                .args(help_arguments)
                .output()
                .expect("equivalent help path");
            assert!(equivalent.status.success(), "{path:?}");
            assert_eq!(equivalent.stdout, output.stdout, "{path:?}");
            assert!(equivalent.stderr.is_empty(), "{path:?}");
        }
    }
}

#[test]
fn completion_scripts_cover_every_supported_shell() {
    for (shell, marker) in [
        ("bash", "complete -F"),
        ("zsh", "compdef"),
        ("fish", "complete -c adocweave"),
        ("powershell", "Register-ArgumentCompleter"),
    ] {
        let output = adocweave()
            .args(["completion", shell])
            .output()
            .expect("completion");
        assert!(output.status.success(), "{shell}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains(marker));
        assert!(stdout.contains("config"), "{shell}");
        assert!(stdout.contains("show"), "{shell}");
        assert!(output.stderr.is_empty());
    }

    let bash = adocweave()
        .args(["completion", "bash"])
        .output()
        .expect("bash completion");
    let stdout = String::from_utf8_lossy(&bash.stdout);
    for token in [
        "convert",
        "preview",
        "check",
        "format",
        "symbols",
        "rules",
        "config",
        "show",
        "completion",
        "--version",
        "--json",
        "--complete",
        "--css",
        "--css-url",
        "--bind",
        "--port",
        "--debounce-ms",
        "--allow-external",
        "--format",
        "--fail-on",
        "--summary",
        "--fix",
        "--diff",
        "--enable-rule",
        "--glob",
        "--project-root",
        "--include",
        "--no-include",
        "--stdin-base",
        "--allow-root",
        "--config",
        "--no-config",
        "--color",
        "human",
        "json",
        "github",
        "sarif",
        "error",
        "warning",
        "never",
        "powershell",
    ] {
        assert!(stdout.contains(token), "bash: {token}");
    }
}

#[test]
fn cli_reports_release_name_and_version() {
    let output = adocweave()
        .arg("--version")
        .output()
        .expect("the adocweave binary should run");

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("adocweave {}\n", env!("CARGO_PKG_VERSION"))
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn cli_reports_machine_readable_release_contracts() {
    let output = adocweave()
        .args(["--version", "--json"])
        .output()
        .expect("the adocweave binary should run");

    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("version JSON");
    assert_eq!(value["name"], "adocweave");
    assert_eq!(value["packageVersion"], env!("CARGO_PKG_VERSION"));
}

#[test]
fn version_options_cannot_be_combined_with_a_command() {
    let output = adocweave()
        .args(["--version", "check"])
        .output()
        .expect("conflicting version and command");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("--version"));
    assert!(stderr.contains("check"));
}

#[test]
fn convert_reads_a_file() {
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/plain/basic.adoc"
    );
    let output = adocweave()
        .args(["convert", fixture])
        .output()
        .expect("the adocweave binary should run");

    assert!(output.status.success());
    assert_eq!(
        output.stdout,
        b"<h1 class=\"document-title\" id=\"_adocweave\">AdocWeave</h1>\n<p>Small steps produce reliable software.</p>\n"
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn convert_writes_render_warnings_to_stderr_and_keeps_stdout_as_html() {
    for color in ["auto", "always", "never"] {
        let output = run_with_stdin(
            &["convert", "--no-config", "--color", color, "-"],
            b"link:javascript:alert(1)[unsafe]\n",
        );

        assert!(output.status.success());
        assert_eq!(output.stdout, b"<p>unsafe</p>\n");
        let stderr = String::from_utf8(output.stderr).expect("diagnostic");
        assert!(stderr.contains("<stdin>:1:6: warning[invalid-url-scheme]:"));
        assert_eq!(stderr.contains("\x1b[33m"), color == "always");
        assert!(!stderr.contains("<p>"));
    }
}

#[test]
fn convert_maps_render_diagnostics_to_included_source_lines_and_byte_columns() {
    let root = tempfile::tempdir().expect("project");
    std::fs::write(
        root.path().join("manual.adoc"),
        "= Title\n\ninclude::part.adoc[]\n",
    )
    .expect("primary source");
    std::fs::write(
        root.path().join("part.adoc"),
        "Included text.\n\n😀 link:javascript:alert(1)[unsafe]\n",
    )
    .expect("included source");

    let output = adocweave()
        .current_dir(root.path())
        .args(["convert", "--no-config", "manual.adoc"])
        .output()
        .expect("included conversion");

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("😀 unsafe"));
    let stderr = String::from_utf8(output.stderr).expect("diagnostic");
    assert!(
        stderr.starts_with("include:part.adoc:3:11: warning[invalid-url-scheme]:"),
        "{stderr}"
    );
    assert!(!stderr.contains("manual.adoc:"));
}

#[test]
fn html_macro_settings_are_independent_and_apply_only_to_regular_html() {
    let root = tempfile::tempdir().expect("project");
    std::fs::write(
        root.path().join("manual.adoc"),
        include_str!("../../../fixtures/macros/html-options.adoc"),
    )
    .expect("source");
    let run = |args: &[&str]| {
        let output = adocweave()
            .current_dir(root.path())
            .args(args)
            .output()
            .expect("command");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).expect("UTF-8 output")
    };
    let plain = run(&["convert", "--no-config", "manual.adoc"]);
    let terminal = run(&["view", "--no-config", "manual.adoc"]);
    let text = "Ctrl+C、保存、保存、 <code>file.txt</code>";
    assert!(plain.contains(text));
    assert!(plain.contains("これは<a "));
    assert!(plain.contains(r#"class="checklist-marker" data-checked="true">☑</span> 既読"#));
    assert!(plain.contains(r#"class="checklist-marker" data-checked="false">☐</span> 未読"#));
    assert!(plain.contains("<li>通常</li>"));

    for (ui, space) in [(false, false), (true, false), (false, true), (true, true)] {
        std::fs::write(
            root.path().join(".adocweave.json"),
            serde_json::json!({"schemaVersion": 3, "settings": {"html": {"renderUiMacros": ui, "preserveCjkMacroSpace": space}}}).to_string(),
        )
        .expect("configuration");
        let config: serde_json::Value =
            serde_json::from_str(&run(&["config", "show"])).expect("config");
        assert_eq!(config["settings"]["html"]["renderUiMacros"], ui);
        assert_eq!(config["settings"]["html"]["preserveCjkMacroSpace"], space);
        let html = run(&["convert", "manual.adoc"]);
        assert_eq!(html.contains("<kbd>Ctrl+C</kbd>"), ui);
        assert_eq!(html.contains(r#"<span class="button">保存</span>"#), ui);
        assert_eq!(
            html.contains(r#"<span class="menu">ファイル › 保存</span>"#),
            ui
        );
        assert!(html.contains("<code>file.txt</code>"));
        assert_eq!(html.contains("これは <a "), space);
        if !ui && !space {
            assert_eq!(html, plain);
        }
    }
    let complete = run(&["convert", "--complete", "manual.adoc"]);
    assert!(complete.contains("<kbd>Ctrl+C</kbd>"));
    assert!(complete.contains("これは <a "));
    let slides = run(&[
        "convert",
        "--to",
        "revealjs",
        "--single-file",
        "manual.adoc",
    ]);
    assert!(slides.contains(text));
    assert!(slides.contains("これは<a "));
    assert!(!slides.contains(r#"class="checklist-marker" data-checked"#));
    assert_eq!(run(&["view", "manual.adoc"]), terminal);
}

#[test]
fn bibliography_labels_are_opt_in_for_regular_html_only() {
    let root = tempfile::tempdir().expect("project");
    std::fs::write(
        root.path().join("manual.adoc"),
        include_str!("../../../fixtures/macros/bibliography-labels.adoc"),
    )
    .expect("source");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"settings":{"html":{"bibliographyLabels":true}}}"#,
    )
    .expect("configuration");
    let convert = |args: &[&str]| {
        let result = adocweave()
            .current_dir(root.path())
            .arg("convert")
            .args(args)
            .arg("manual.adoc")
            .output()
            .expect("conversion");
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        String::from_utf8(result.stdout).expect("HTML")
    };
    let label = r#"class="bibliography-anchor">[47]</span>"#;
    assert!(convert(&[]).contains(label));
    assert!(convert(&["--complete"]).contains(label));
    assert!(!convert(&["--no-config"]).contains(label));
    let slides = convert(&["--to", "revealjs", "--single-file"]);
    assert!(slides.contains(r#"class="bibliography-anchor"></span>"#));
    assert!(!slides.contains(label));
}

#[test]
fn convert_preserves_notes_as_a_regular_role_without_a_render_error() {
    let root = tempfile::tempdir().expect("project");
    std::fs::write(
        root.path().join("manual.adoc"),
        "[.notes]\n--\nPrivate explanation.\n--\n",
    )
    .expect("source");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"settings":{"html":{"roles":["notes"]}}}"#,
    )
    .expect("configuration");

    for configured in [false, true] {
        let mut command = adocweave();
        command.current_dir(root.path()).arg("convert");
        if !configured {
            command.arg("--no-config");
        }
        let output = command.arg("manual.adoc").output().expect("conversion");

        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(output.stderr.is_empty());
        let html = String::from_utf8(output.stdout).expect("HTML");
        assert!(html.contains("Private explanation."));
        assert_eq!(html.contains("role-notes"), configured);
    }
}

#[cfg(unix)]
#[test]
fn file_arguments_accept_non_utf8_paths() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let root = tempfile::tempdir().expect("project");
    let path = root
        .path()
        .join(OsString::from_vec(b"document-\xff.adoc".to_vec()));
    std::fs::write(&path, "paragraph\n").expect("document");

    let output = adocweave()
        .args(["check", "--format", "json"])
        .arg(path)
        .output()
        .expect("non-UTF-8 path");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"[]");
}

#[test]
fn format_reads_standard_input() {
    let source = b"= Document\n\nParagraph\n";
    let output = run_with_stdin(&["format", "-"], source);

    assert!(output.status.success());
    assert_eq!(output.stdout, source);
    assert!(output.stderr.is_empty());
}

#[test]
fn invalid_utf8_is_a_user_facing_error() {
    let output = run_with_stdin(&["convert", "-"], &[b'a', 0xff]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(stderr.contains("input is not valid UTF-8"));
    assert!(stderr.contains("offset 1"));
}

#[test]
fn missing_file_is_a_user_facing_error() {
    let missing = "fixtures/plain/does-not-exist.adoc";
    let output = adocweave()
        .args(["check", missing])
        .output()
        .expect("the adocweave binary should run");
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(stderr.contains("could not read"));
    assert!(stderr.contains(missing));
}

#[test]
fn check_supports_human_and_json_diagnostics() {
    let source = b"trailing \n";
    let human = run_with_stdin(&["check", "-"], source);
    let json = run_with_stdin(&["check", "--format", "json", "-"], source);

    assert!(human.status.success());
    assert!(
        String::from_utf8_lossy(&human.stdout)
            .contains("1:9: warning[trailing-whitespace]: trailing whitespace")
    );
    assert!(json.status.success());
    let records = serde_json::from_slice::<Vec<serde_json::Value>>(&json.stdout)
        .expect("check JSON is an array");
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["id"], "trailing-whitespace@8:9");
    assert_eq!(records[0]["sourceId"], "<stdin>");
    assert_eq!(records[0]["related"], serde_json::json!([]));
    assert_eq!(records[0]["fixes"][0]["applicability"], "always");
}

/// Every path emits the same keys, so a consumer that reads one record reads all
/// of them. A document that gains an include used to change the key set.
#[test]
fn check_json_records_share_one_key_set() {
    let expected = [
        "code", "fixes", "id", "message", "range", "related", "severity", "sourceId",
    ];
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("part.adoc"), "== Included\n\ntrailing \n").expect("part");
    std::fs::write(
        root.path().join("root.adoc"),
        "= Root\n\ntrailing \n\ninclude::part.adoc[]\n\nxref:missing.adoc[missing]\n",
    )
    .expect("root document");

    for arguments in [
        vec!["check", "--format", "json", "root.adoc"],
        vec!["check", "--format", "json", "--include", "root.adoc"],
    ] {
        let output = adocweave()
            .current_dir(root.path())
            .args(&arguments)
            .output()
            .expect("command");
        let records = serde_json::from_slice::<Vec<serde_json::Value>>(&output.stdout)
            .unwrap_or_else(|error| panic!("{arguments:?} produced invalid JSON: {error}"));
        assert!(!records.is_empty(), "{arguments:?} produced no diagnostics");
        for record in &records {
            let mut keys = record
                .as_object()
                .expect("each record is an object")
                .keys()
                .filter(|key| !["target", "line", "column"].contains(&key.as_str()))
                .cloned()
                .collect::<Vec<_>>();
            keys.sort();
            assert_eq!(keys, expected, "{arguments:?} record {record}");
        }
    }
}

#[test]
fn check_uses_one_failure_threshold_for_every_output_format() {
    let source = b"trailing \n";
    for format in ["human", "json", "github", "sarif"] {
        let failed = run_with_stdin(
            &["check", "--format", format, "--fail-on", "warning", "-"],
            source,
        );
        assert!(!failed.status.success(), "{format} should fail on warnings");

        let passed = run_with_stdin(
            &["check", "--format", format, "--fail-on", "never", "-"],
            source,
        );
        assert!(passed.status.success(), "{format} should honor never");
    }
}

#[test]
fn invalid_project_config_fails_regardless_of_threshold_and_output_format() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-invalid-config-ci-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(root.join(".adocweave.json"), r#"{"schemaVersion":2}"#)
        .expect("write obsolete config");
    std::fs::write(root.join("document.adoc"), "content\n").expect("write document");

    for format in ["human", "json", "github", "sarif"] {
        let output = adocweave()
            .current_dir(&root)
            .args([
                "check",
                "--format",
                format,
                "--fail-on",
                "never",
                "document.adoc",
            ])
            .output()
            .expect("configuration failure");
        assert!(
            !output.status.success(),
            "{format} must not suppress an input failure"
        );
        assert!(output.stdout.is_empty(), "{format}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("schemaVersion"),
            "{format}"
        );
    }

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn check_emits_sarif_with_stable_rule_and_source_location() {
    let output = run_with_stdin(
        &["check", "--format", "sarif", "--summary", "-"],
        b"trailing \n",
    );

    assert!(output.status.success());
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("valid SARIF JSON");
    assert_eq!(value["version"], "2.1.0");
    assert_eq!(value["runs"][0]["tool"]["driver"]["name"], "AdocWeave");
    assert_eq!(
        value["runs"][0]["results"][0]["ruleId"],
        "trailing-whitespace"
    );
    assert_eq!(
        value["runs"][0]["results"][0]["partialFingerprints"]["adocweaveDiagnosticId"],
        "trailing-whitespace@8:9"
    );
    assert_eq!(
        value["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
        "<stdin>"
    );
    assert_eq!(
        value["runs"][0]["results"][0]["locations"][0]["physicalLocation"]["region"]["startColumn"],
        9
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "adocweave check: errors=0, warnings=1, information=0, hints=0\n"
    );
}

#[test]
fn multi_file_sarif_is_one_log_with_one_run() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-sarif-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(root.join("a.adoc"), "a \n").expect("first");
    std::fs::write(root.join("b.adoc"), "b \n").expect("second");

    let output = adocweave()
        .args(["check", "--format", "sarif", "--fail-on", "never"])
        .arg(&root)
        .output()
        .expect("SARIF check");
    assert!(output.status.success());
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("one SARIF document");
    assert_eq!(value["runs"].as_array().expect("runs").len(), 1);
    assert_eq!(
        value["runs"][0]["results"]
            .as_array()
            .expect("results")
            .len(),
        2
    );

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn check_emits_github_annotations_and_an_opt_in_stderr_summary() {
    let output = run_with_stdin(
        &["check", "--format", "github", "--summary", "-"],
        b"trailing \n",
    );

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.starts_with(
        "::warning file=<stdin>,line=1,col=9,title=trailing-whitespace::trailing whitespace\n"
    ));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "adocweave check: errors=0, warnings=1, information=0, hints=0\n"
    );
}

#[test]
fn check_rejects_unknown_ci_contract_values() {
    for arguments in [
        ["check", "--format", "yaml", "-"],
        ["check", "--fail-on", "information", "-"],
    ] {
        let output = run_with_stdin(&arguments, b"");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn portable_settings_preserve_diagnostic_positions_and_html_options() {
    let root = tempfile::tempdir().unwrap();
    let manual = include_str!("../../../fixtures/config/portable/manual.adoc");
    std::fs::write(root.path().join("manual.adoc"), manual).unwrap();
    std::fs::write(
        root.path().join(".adocweave.json"),
        include_str!("../../../fixtures/config/portable/.adocweave.json"),
    )
    .unwrap();
    let run = |args: &[&str]| {
        adocweave()
            .current_dir(root.path())
            .args(args)
            .output()
            .unwrap()
    };
    let report = run(&["check", "--format", "json", "manual.adoc"]);
    assert_eq!(report.status.code(), Some(1));
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&report.stdout).unwrap();
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "macro-boundary");
    assert_eq!(diagnostics[0]["severity"], "error");
    let start = manual.find("footnote:").unwrap();
    assert_eq!(
        diagnostics[0]["range"],
        serde_json::json!({"start":start, "end":start+8})
    );
    let converted = run(&["convert", "--complete", "manual.adoc"]);
    assert!(converted.status.success());
    let html = String::from_utf8(converted.stdout).unwrap();
    assert!(html.contains(r#"<p class="role-memo"><kbd>Ctrl+C</kbd>"#));
    assert!(html.contains("これは <a "));
    assert!(html.contains(r#"class="bibliography-anchor">[Guide]</span>"#));
}

#[test]
fn a_cli_rule_override_preserves_the_nearest_configuration_severity() {
    let root = tempfile::tempdir().unwrap();
    let docs = root.path().join("docs");
    std::fs::create_dir(&docs).unwrap();
    let source = "説明です。footnote:[例]\n";
    std::fs::write(root.path().join("root.adoc"), source).unwrap();
    std::fs::write(docs.join("manual.adoc"), source).unwrap();
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3}"#,
    )
    .unwrap();
    std::fs::write(
        docs.join(".adocweave.json"),
        r#"{
        "schemaVersion": 3,
        "settings": {"lint": {"rules": {"macro-boundary": {"severity": "error"}}}}
    }"#,
    )
    .unwrap();
    let run = |args: &[&str]| {
        adocweave()
            .current_dir(root.path())
            .args(["check", "--format", "json"])
            .args(args)
            .args(["root.adoc", "docs/manual.adoc"])
            .output()
            .unwrap()
    };
    let defaults = run(&[]);
    assert!(defaults.status.success());
    assert_eq!(defaults.stdout, b"[]");
    let enabled = run(&["--enable-rule", "macro-boundary"]);
    assert_eq!(enabled.status.code(), Some(1));
    let diagnostics: Vec<serde_json::Value> = serde_json::from_slice(&enabled.stdout).unwrap();
    assert_eq!(diagnostics.len(), 2);
    for item in diagnostics {
        assert_eq!(item["code"], "macro-boundary");
        assert_eq!(
            item["severity"],
            if item["sourceId"] == "root.adoc" {
                "warning"
            } else {
                "error"
            }
        );
    }
    assert!(
        run(&[
            "--config",
            ".adocweave.json",
            "--enable-rule",
            "macro-boundary"
        ])
        .status
        .success()
    );
}

#[test]
fn project_config_is_discovered_and_can_be_disabled_explicitly() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-config-cli-{unique}"));
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).expect("create project");
    std::fs::write(
        root.join(".adocweave.json"),
        include_str!("../../../fixtures/config/shared-v3/.adocweave.json"),
    )
    .expect("write config");
    std::fs::write(docs.join("manual.adoc"), "One\n\nTwo\n").expect("write document");

    let configured = adocweave()
        .current_dir(&root)
        .args(["format", "docs/manual.adoc"])
        .output()
        .expect("run configured formatter");
    assert!(configured.status.success());
    assert_eq!(configured.stdout, b"One\r\n\r\nTwo");

    let defaults = adocweave()
        .current_dir(&root)
        .args(["format", "--no-config", "docs/manual.adoc"])
        .output()
        .expect("run default formatter");
    assert!(defaults.status.success());
    assert_eq!(defaults.stdout, b"One\n\nTwo\n");

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn project_config_bounds_cli_diagnostics_before_json_projection() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-config-limit-cli-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(
        root.join(".adocweave.json"),
        r#"{"schemaVersion":3,"settings":{"lint":{"maxLineLength":4}},"project":{"maxLintDiagnostics":1}}"#,
    )
    .expect("write config");
    std::fs::write(root.join("manual.adoc"), "long \n*x\n").expect("write document");

    let output = adocweave()
        .current_dir(&root)
        .args(["check", "--format", "json", "manual.adoc"])
        .output()
        .expect("run configured check");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    let diagnostics = diagnostics.as_array().expect("diagnostic array");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["code"], "trailing-whitespace");

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn commands_validate_only_the_configuration_paths_they_consume() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-config-scope-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(
        root.join(".adocweave.json"),
        r#"{"schemaVersion":3,"settings":{"html":{"documentMode":"complete"}},"project":{"stylesheetFiles":["missing.css"]}}"#,
    )
    .expect("write config");
    std::fs::write(root.join("manual.adoc"), "text\n").expect("write document");

    let checked = adocweave()
        .current_dir(&root)
        .args(["check", "manual.adoc"])
        .output()
        .expect("check");
    assert!(checked.status.success());

    let converted = adocweave()
        .current_dir(&root)
        .args(["convert", "manual.adoc"])
        .output()
        .expect("convert");
    assert!(!converted.status.success());
    assert!(String::from_utf8_lossy(&converted.stderr).contains("missing.css"));

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn configured_include_accepts_explicit_roots_without_a_redundant_flag() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-config-include-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(
        root.join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"include":true}}}"#,
    )
    .expect("write config");
    std::fs::write(root.join("manual.adoc"), "include::part.adoc[]\n").expect("root");
    std::fs::write(root.join("part.adoc"), "included\n").expect("part");

    let output = adocweave()
        .current_dir(&root)
        .args(["convert", "--allow-root", ".", "manual.adoc"])
        .output()
        .expect("configured include");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("included"));

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn config_show_reports_source_and_redacts_attribute_values() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-config-show-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    let config = root.join("project.json");
    std::fs::write(
        &config,
        r#"{
            "schemaVersion": 3,
            "settings": {"syntaxMode": "strict", "html": {"documentMode": "complete"}},
            "project": {
                "attributes": {"token": {"value": "do-not-print"}, "hidden": {"unset": true}},
                "maxLintDiagnostics": 1001,
                "math": {"extensions": ["mathtools", "color"]}
            }
        }"#,
    )
    .expect("write config");

    let output = adocweave()
        .current_dir(&root)
        .args(["config", "show", "--config", "project.json"])
        .output()
        .expect("show config");
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).expect("UTF-8 JSON");
    assert!(!stdout.contains("do-not-print"));
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("config JSON");
    assert_eq!(
        value["source"],
        config.canonicalize().unwrap().to_string_lossy().as_ref()
    );
    assert_eq!(value["schemaVersion"], 3);
    assert_eq!(value["settings"]["syntaxMode"], "strict");
    assert_eq!(value["settings"]["html"]["documentMode"], "complete");
    assert!(value["settings"]["lint"].get("maxDiagnostics").is_none());
    assert_eq!(value["project"]["maxLintDiagnostics"], 1001);
    assert_eq!(value["project"]["attributes"]["token"]["state"], "set");
    assert_eq!(value["project"]["attributes"]["hidden"]["state"], "unset");
    assert_eq!(
        value["project"]["math"]["extensions"],
        serde_json::json!(["color", "mathtools"])
    );

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn config_show_lists_the_roles_allowed_in_html() {
    let root = tempfile::tempdir().expect("project");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"settings":{"html":{"roles":["memo","Callout_1","memo"]}}}"#,
    )
    .expect("configuration");
    std::fs::write(
        root.path().join("manual.adoc"),
        "[.memo.Callout_1.hidden]\nText.\n",
    )
    .expect("source");
    let run = |args: &[&str]| {
        let output = adocweave()
            .current_dir(root.path())
            .args(args)
            .output()
            .expect("command");
        assert!(output.status.success());
        String::from_utf8(output.stdout).expect("UTF-8 output")
    };
    let defaults: serde_json::Value =
        serde_json::from_str(&run(&["config", "show", "--no-config"])).expect("defaults");
    assert_eq!(defaults["settings"]["html"]["roles"], serde_json::json!([]));
    let config: serde_json::Value =
        serde_json::from_str(&run(&["config", "show"])).expect("config");
    assert_eq!(
        config["settings"]["html"]["roles"],
        serde_json::json!(["Callout_1", "memo"])
    );
    let html = run(&["convert", "manual.adoc"]);
    assert!(html.contains("role-memo"));
    assert!(html.contains("role-Callout_1"));
    assert!(!html.contains("role-hidden"));
}

#[test]
fn format_write_recurses_deterministically_and_preserves_file_mode() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-format-write-{unique}"));
    let nested = root.join("nested");
    std::fs::create_dir_all(&nested).expect("create project");
    let first = root.join("a.adoc");
    let second = nested.join("b.adoc");
    std::fs::write(&first, "a  \n").expect("first");
    std::fs::write(&second, "b  \r\nline").expect("second");
    std::fs::write(root.join("ignored.txt"), "ignored  \n").expect("ignored");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&first, std::fs::Permissions::from_mode(0o640))
            .expect("permissions");
    }

    let output = adocweave()
        .args(["format", "--write", "--summary"])
        .arg(&root)
        .output()
        .expect("format directory");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "a\n");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), "b\r\nline");
    assert_eq!(
        std::fs::read_to_string(root.join("ignored.txt")).unwrap(),
        "ignored  \n"
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "adocweave format: files=2, changed=2, updated=2, unchanged=0, failed=0\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&first).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn format_diff_does_not_modify_inputs_and_dry_run_is_rejected() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-format-diff-{unique}"));
    std::fs::create_dir(&root).expect("project");
    let document = root.join("manual.adoc");
    std::fs::write(&document, "text  \n").expect("document");

    let diff = adocweave()
        .args(["format", "--diff"])
        .arg(&document)
        .output()
        .expect("diff");
    assert!(diff.status.success());
    let stdout = String::from_utf8_lossy(&diff.stdout);
    assert!(stdout.contains("--- a/"));
    assert!(stdout.contains("-text  "));
    assert!(stdout.contains("+text"));
    assert_eq!(std::fs::read_to_string(&document).unwrap(), "text  \n");

    let dry_run = adocweave()
        .args(["format", "--write", "--dry-run"])
        .arg(&document)
        .output()
        .expect("dry run");
    assert!(!dry_run.status.success());
    assert_eq!(std::fs::read_to_string(&document).unwrap(), "text  \n");
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn format_write_rejects_standard_input() {
    let output = adocweave()
        .args(["format", "--write", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write as _;

            child
                .stdin
                .as_mut()
                .expect("standard input")
                .write_all(b"text  \n")?;
            child.wait_with_output()
        })
        .expect("format standard input");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("format --write requires file inputs")
    );
}

#[test]
fn check_fix_applies_only_always_safe_non_conflicting_edits() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-check-fix-{unique}"));
    std::fs::create_dir(&root).expect("project");
    let first = root.join("a.adoc");
    let second = root.join("b.adoc");
    std::fs::write(&first, "first  \n").expect("first");
    std::fs::write(&second, "second  \n").expect("second");

    let diff = adocweave()
        .args(["check", "--fix", "--diff", "--summary"])
        .args([&first, &second])
        .output()
        .expect("fix diff");
    assert!(diff.status.success());
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "first  \n");
    assert!(String::from_utf8_lossy(&diff.stdout).contains("--- a/"));
    assert_eq!(
        String::from_utf8_lossy(&diff.stderr),
        "adocweave check: errors=0, warnings=0, information=0, hints=0, changed=2\n"
    );

    let output = adocweave()
        .args(["check", "--fix", "--summary"])
        .args([&first, &second])
        .output()
        .expect("fix");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "first\n");
    assert_eq!(std::fs::read_to_string(&second).unwrap(), "second\n");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "adocweave check: errors=0, warnings=0, information=0, hints=0, files=2, changed=2, updated=2, unchanged=0, failed=0\n"
    );
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn check_glob_deduplicates_files_and_emits_source_ids() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-check-glob-{unique}"));
    let nested = root.join("nested");
    std::fs::create_dir_all(&nested).expect("project");
    let first = root.join("a.adoc");
    let second = nested.join("b.adoc");
    std::fs::write(&first, "first  \n").expect("first");
    std::fs::write(&second, "second  \n").expect("second");

    let output = adocweave()
        .current_dir(&root)
        .args(["check", "--format", "json", "--glob", "**/*.adoc", "a.adoc"])
        .output()
        .expect("glob");
    assert!(output.status.success());
    let diagnostics: Vec<serde_json::Value> =
        serde_json::from_slice(&output.stdout).expect("diagnostic JSON");
    assert_eq!(diagnostics.len(), 2);
    let source_ids = diagnostics
        .iter()
        .map(|diagnostic| diagnostic["sourceId"].as_str().unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(source_ids.len(), 2);

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn multi_file_check_resolves_includes_from_each_file_parent() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-check-relative-base-{unique}"));
    let resources = root.join("resources");
    std::fs::create_dir_all(&resources).expect("resources");
    std::fs::write(resources.join("part.adoc"), "part\n").expect("include");
    std::fs::write(root.join("a.adoc"), "include::resources/part.adoc[]\n").expect("first");
    std::fs::write(root.join("b.adoc"), "include::resources/part.adoc[]\n").expect("second");

    let output = adocweave()
        .current_dir(&root)
        .args(["check", "--include", "a.adoc", "b.adoc"])
        .output()
        .expect("multi-file check");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn color_never_is_plain_and_color_always_is_explicit() {
    let plain = run_with_stdin(&["check", "--color", "never", "-"], b"text  \n");
    let colored = run_with_stdin(&["check", "--color", "always", "-"], b"text  \n");
    assert!(!plain.stdout.contains(&0x1b));
    assert!(colored.stdout.contains(&0x1b));
}

#[cfg(unix)]
#[test]
fn explicit_symlink_inputs_are_rejected_without_modifying_the_target() {
    use std::os::unix::fs::symlink;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-format-symlink-{unique}"));
    std::fs::create_dir(&root).expect("project");
    let target = root.join("target.adoc");
    let link = root.join("link.adoc");
    std::fs::write(&target, "target  \n").expect("target");
    symlink(&target, &link).expect("symlink");

    let output = adocweave()
        .args(["format", "--write"])
        .arg(&link)
        .output()
        .expect("format");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("symbolic links"));
    assert_eq!(std::fs::read_to_string(&target).unwrap(), "target  \n");
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn check_enables_macro_boundary_as_an_opt_in_rule() {
    let source = "本文xref:guide.adoc[Guide]\n".as_bytes();
    let default = run_with_stdin(&["check", "--format", "json", "-"], source);
    let human = run_with_stdin(
        &[
            "check",
            "--enable-rule",
            "macro-boundary",
            "--enable-rule",
            "macro-boundary",
            "-",
        ],
        source,
    );
    let json = run_with_stdin(
        &[
            "check",
            "--format",
            "json",
            "--enable-rule",
            "macro-boundary",
            "-",
        ],
        source,
    );

    assert!(default.status.success());
    assert!(!String::from_utf8_lossy(&default.stdout).contains("macro-boundary"));
    assert!(human.status.success());
    assert!(
        String::from_utf8_lossy(&human.stdout)
            .contains("1:7: warning[macro-boundary]: xref inline macro")
    );
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("diagnostic JSON");
    assert_eq!(diagnostics.as_array().expect("diagnostics").len(), 1);
    assert_eq!(diagnostics[0]["code"], "macro-boundary");
    assert_eq!(diagnostics[0]["severity"], "warning");
    assert_eq!(diagnostics[0]["range"]["start"], 6);
    assert_eq!(diagnostics[0]["range"]["end"], 10);
}

#[test]
fn check_rejects_unknown_default_and_catalog_rule_enabling() {
    for arguments in [
        vec!["check", "--enable-rule", "unknown-rule", "-"],
        vec!["check", "--enable-rule", "trailing-whitespace", "-"],
    ] {
        let output = run_with_stdin(&arguments, b"");
        assert!(!output.status.success(), "{arguments:?}");
        assert!(output.stdout.is_empty());
    }

    let output = adocweave()
        .args(["rules", "--format", "json"])
        .output()
        .expect("catalog");
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("catalog JSON");
    let rule = value["rules"]
        .as_array()
        .expect("rules")
        .iter()
        .find(|rule| rule["code"] == "macro-boundary")
        .expect("macro-boundary rule");
    assert_eq!(rule["enabledByDefault"], false);
    assert_eq!(rule["userConfigurable"], true);
    assert_eq!(rule["fixable"], true);
}

#[test]
fn rules_lists_the_typed_catalog_without_reading_input() {
    let output = adocweave()
        .args(["rules", "--format", "json"])
        .stdin(Stdio::null())
        .output()
        .expect("the adocweave binary should run");

    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).expect("catalog JSON");
    assert_eq!(value["schemaVersion"], 1);
    assert_eq!(value["packageVersion"], adocweave_core::VERSION);
    let rules = value["rules"].as_array().expect("rules");
    assert!(!rules.is_empty());
    assert!(
        rules
            .windows(2)
            .all(|pair| pair[0]["code"].as_str() < pair[1]["code"].as_str())
    );
    assert!(rules.iter().all(|rule| {
        rule.get("defaultSeverity").is_some()
            && rule.get("enabledByDefault").is_some()
            && rule.get("description").is_some()
            && rule.get("fixable").is_some()
    }));
}

#[test]
fn rules_has_human_output_and_rejects_document_options() {
    let human = adocweave()
        .args(["rules"])
        .stdin(Stdio::null())
        .output()
        .expect("human catalog");
    assert!(human.status.success());
    let stdout = String::from_utf8_lossy(&human.stdout);
    assert!(stdout.starts_with("CODE\tDEFAULT\tSEVERITY\tFIXABLE\tDESCRIPTION\n"));
    assert!(stdout.contains("macro-boundary\tdisabled\twarning\tyes\t"));

    for arguments in [
        vec!["rules", "document.adoc"],
        vec!["rules", "--include"],
        vec!["rules", "--format", "sarif"],
    ] {
        let output = adocweave()
            .args(arguments)
            .stdin(Stdio::null())
            .output()
            .expect("the adocweave binary should run");
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn multi_file_format_preflights_configured_includes_before_writing() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-format-include-{unique}"));
    std::fs::create_dir(&root).expect("create project");
    std::fs::write(
        root.join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"include":true,"roots":["."]}}}"#,
    )
    .expect("write config");
    let first = root.join("a.adoc");
    let second = root.join("b.adoc");
    std::fs::write(&first, "a  \n").expect("first");
    std::fs::write(&second, "include::missing.adoc[]\nb  \n").expect("second");

    let output = adocweave()
        .current_dir(&root)
        .args(["format", "--write", "."])
        .output()
        .expect("format directory");
    assert!(!output.status.success());
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "a  \n");
    assert_eq!(
        std::fs::read_to_string(&second).unwrap(),
        "include::missing.adoc[]\nb  \n"
    );

    std::fs::remove_dir_all(root).expect("remove project");
}

#[test]
fn local_target_check_is_explicit_and_fails_for_missing_files() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = b"xref:missing-v011-target.adoc[missing]\n\
include::missing-v011-include.adoc[]\n\
include::missing-v011-optional.adoc[optional]\n\
ifdef::never[]\n\
include::missing-v011-inactive.adoc[]\n\
endif::[]\n";

    let default = run_with_stdin(&["check", "--format", "json", "-"], source);
    let checked = run_with_stdin(
        &[
            "check",
            "--format",
            "json",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "-",
        ],
        source,
    );

    assert!(default.status.success());
    assert!(!String::from_utf8_lossy(&default.stdout).contains("local-target-"));
    assert!(!checked.status.success());
    assert!(checked.stderr.is_empty());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&checked.stdout).expect("local target JSON");
    let local = diagnostics
        .as_array()
        .expect("array")
        .iter()
        .filter(|value| value["code"] == "local-target-missing")
        .collect::<Vec<_>>();
    assert_eq!(local.len(), 2);
    assert_eq!(local[0]["target"], "missing-v011-target.adoc");
    assert_eq!(local[0]["line"], 1);
    assert_eq!(local[0]["column"], 6);
    assert_eq!(local[1]["target"], "missing-v011-include.adoc");
}

#[cfg(unix)]
fn run_permission_fixture(root: &std::path::Path, json: bool) -> Output {
    fn command(root: &std::path::Path, json: bool) -> Command {
        let mut command = adocweave();
        command
            .current_dir(root)
            .args(["check", "--project-root", "."]);
        if json {
            command.args(["--format", "json"]);
        }
        command.arg("root.adoc");
        command
    }

    let output = command(root, json).output().expect("permission fixture");
    if !output.status.success() {
        return output;
    }

    use std::os::unix::process::CommandExt;
    command(root, json)
        .uid(65_534)
        .gid(65_534)
        .output()
        .expect("permission fixture as an unprivileged user")
}

#[cfg(unix)]
#[test]
fn local_target_permission_failure_has_stable_cli_contract() {
    use std::os::unix::fs::PermissionsExt;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-local-permission-{unique}"));
    let blocked = root.join("blocked");
    std::fs::create_dir_all(&blocked).expect("fixture directory");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o755))
        .expect("project root permissions");
    std::fs::write(
        root.join("root.adoc"),
        include_str!("../../../fixtures/local-target/permission-limit/permission/root.adoc"),
    )
    .expect("root fixture");
    std::fs::write(
        blocked.join("target.adoc"),
        include_str!(
            "../../../fixtures/local-target/permission-limit/permission/blocked/target.adoc"
        ),
    )
    .expect("target fixture");
    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o000))
        .expect("blocked directory permissions");

    let human = run_permission_fixture(&root, false);
    assert!(!human.status.success());
    assert!(human.stderr.is_empty());
    assert_eq!(
        human.stdout,
        b"root.adoc:1:6: error[local-target-permission-denied]: local target cannot be read (target: blocked/target.adoc)\n"
    );

    let json = run_permission_fixture(&root, true);
    assert!(!json.status.success());
    assert!(json.stderr.is_empty());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("permission JSON");
    assert_eq!(diagnostics.as_array().expect("array").len(), 1);
    assert_eq!(
        diagnostics[0]["id"],
        "local-target-permission-denied@root.adoc:5:24"
    );
    assert_eq!(diagnostics[0]["code"], "local-target-permission-denied");
    assert_eq!(diagnostics[0]["sourceId"], "root.adoc");
    assert_eq!(
        diagnostics[0]["range"],
        serde_json::json!({ "start": 5, "end": 24 })
    );
    assert_eq!(diagnostics[0]["target"], "blocked/target.adoc");

    std::fs::set_permissions(&blocked, std::fs::Permissions::from_mode(0o755))
        .expect("restore directory permissions");
    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn local_target_inspection_limit_has_stable_cli_contract() {
    let root = tempfile::tempdir().expect("inspection limit directory");
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"resources":{"maxFiles":1}}}"#,
    )
    .expect("inspection limit configuration");
    std::fs::write(
        root.path().join("root.adoc"),
        "xref:first.adoc[first]\nxref:second.adoc[second]\n",
    )
    .expect("inspection limit root");
    std::fs::write(root.path().join("first.adoc"), "first\n").expect("first inspection target");
    std::fs::write(root.path().join("second.adoc"), "second\n").expect("second inspection target");
    let run = |json: bool, include: bool| {
        let mut command = adocweave();
        command.current_dir(root.path()).args([
            "check",
            "--config",
            ".adocweave.json",
            "--project-root",
            ".",
        ]);
        if !include {
            command.arg("--no-include");
        }
        if json {
            command.args(["--format", "json"]);
        }
        command
            .arg("root.adoc")
            .output()
            .expect("inspection limit fixture")
    };

    let human = run(false, true);
    assert!(!human.status.success());
    assert!(human.stderr.is_empty());
    assert_eq!(
        human.stdout,
        b"root.adoc:1:6: error[local-target-limit-exceeded]: local target inspection limit exceeded (target: first.adoc)\nroot.adoc:2:6: error[local-target-limit-exceeded]: local target inspection limit exceeded (target: second.adoc)\n"
    );

    let without_include = run(false, false);
    assert_eq!(without_include.status, human.status);
    assert_eq!(without_include.stderr, human.stderr);
    assert_eq!(without_include.stdout, human.stdout);

    let mut stdin = adocweave();
    let mut stdin = stdin
        .current_dir(root.path())
        .args([
            "check",
            "--config",
            ".adocweave.json",
            "--no-include",
            "--project-root",
            ".",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("stdin inspection limit command");
    stdin
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(b"xref:first.adoc[first]\nxref:second.adoc[second]\n")
        .expect("stdin source");
    let stdin = stdin.wait_with_output().expect("stdin inspection limit");
    assert!(!stdin.status.success());
    assert!(stdin.stderr.is_empty());
    assert_eq!(
        stdin.stdout,
        b"<stdin>:2:6: error[local-target-limit-exceeded]: local target inspection limit exceeded (target: second.adoc)\n"
    );

    let json = run(true, true);
    assert!(!json.status.success());
    assert!(json.stderr.is_empty());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&json.stdout).expect("inspection limit JSON");
    assert_eq!(diagnostics.as_array().expect("array").len(), 2);
    assert_eq!(
        diagnostics[0]["id"],
        "local-target-limit-exceeded@root.adoc:5:15"
    );
    assert_eq!(diagnostics[0]["code"], "local-target-limit-exceeded");
    assert_eq!(diagnostics[0]["sourceId"], "root.adoc");
    assert_eq!(
        diagnostics[0]["range"],
        serde_json::json!({ "start": 5, "end": 15 })
    );
    assert_eq!(diagnostics[0]["target"], "first.adoc");
    assert_eq!(
        diagnostics[1]["id"],
        "local-target-limit-exceeded@root.adoc:28:39"
    );
    assert_eq!(diagnostics[1]["code"], "local-target-limit-exceeded");
    assert_eq!(diagnostics[1]["sourceId"], "root.adoc");
    assert_eq!(
        diagnostics[1]["range"],
        serde_json::json!({ "start": 28, "end": 39 })
    );
    assert_eq!(diagnostics[1]["target"], "second.adoc");
}

#[test]
fn local_target_check_accepts_every_supported_fixture_kind() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/local-target/all-kinds"
    );
    let document = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/local-target/all-kinds/root.adoc"
    );
    let output = adocweave()
        .args([
            "check",
            "--project-root",
            root,
            "--format",
            "json",
            document,
        ])
        .output()
        .expect("all local target kinds");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(output.stdout, b"[]");
}

#[test]
fn local_target_inspection_does_not_mix_valid_and_unverifiable_references() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("README.adoc"), "Guide\n").unwrap();
    let valid = "image::README.adoc[]";
    let invalid = "image::README.adoc?{missing}[]";
    for (first, second, line) in [(valid, invalid, 3), (invalid, valid, 1)] {
        let input = format!("{first}\n\n{second}\n");
        let output = run_with_stdin(
            &[
                "check",
                "--no-config",
                "--project-root",
                root.path().to_str().unwrap(),
                "--summary",
                "--format",
                "json",
                "-",
            ],
            input.as_bytes(),
        );
        assert_eq!(output.status.code(), Some(1), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("errors=1,"));
        let records: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).unwrap();
        let mut errors = records.iter().filter(|item| item["severity"] == "error");
        let error = errors.next().expect("unverifiable reference");
        assert_eq!(error["code"], "local-target-unverifiable");
        assert_eq!(error["target"], "README.adoc?{missing}");
        assert_eq!(error["line"], line);
        assert!(errors.next().is_none());
    }
}

#[test]
fn local_target_check_classifies_paths_and_ignores_external_targets() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-local-paths-{unique}"));
    std::fs::create_dir_all(root.join("directory")).expect("directory");
    let document = root.join("root.adoc");
    std::fs::write(
        &document,
        "xref:directory[dir]\nxref:../outside.adoc[out]\nlink:bad%0Aname[bad]\nlink:http//example.com[incomplete]\nlink:https://example.com[web]\n",
    )
    .expect("source");

    let output = adocweave()
        .args([
            "check",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "--format",
            "json",
            document.to_str().expect("UTF-8 document"),
        ])
        .output()
        .expect("local target check");
    assert!(!output.status.success());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    let codes = diagnostics
        .as_array()
        .expect("array")
        .iter()
        .map(|value| value["code"].as_str().expect("code"))
        .filter(|code| code.starts_with("local-target-"))
        .collect::<Vec<_>>();
    assert_eq!(
        codes,
        vec![
            "local-target-not-file",
            "local-target-outside-root",
            "local-target-unverifiable",
            "local-target-unverifiable"
        ]
    );

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn local_target_human_output_escapes_control_characters() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = run_with_stdin(
        &[
            "check",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "-",
        ],
        b"link:bad\x1bname[target]\n",
    );

    assert!(!output.status.success());
    assert!(!output.stdout.contains(&0x1b));
    assert!(String::from_utf8_lossy(&output.stdout).contains(r"bad\u{1b}name"));
}

#[test]
fn local_target_columns_use_utf8_bytes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let output = run_with_stdin(
        &[
            "check",
            "--format",
            "json",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "-",
        ],
        "あ xref:missing-unicode.adoc[target]\n".as_bytes(),
    );
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    let local = diagnostics
        .as_array()
        .expect("array")
        .iter()
        .find(|value| value["code"] == "local-target-missing")
        .expect("local diagnostic");
    assert_eq!(local["column"], 10);
}

#[test]
fn local_target_file_base_uses_the_document_parent() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-local-base-{unique}"));
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).expect("docs");
    std::fs::write(docs.join("root.adoc"), "xref:target.adoc[target]\n").expect("source");
    std::fs::write(docs.join("target.adoc"), "= Target\n").expect("target");

    let output = adocweave()
        .current_dir(&docs)
        .args(["check", "--project-root", "..", "root.adoc"])
        .output()
        .expect("local target check");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[cfg(unix)]
#[test]
fn local_target_check_rejects_symlink_escape_and_keeps_duplicate_positions() {
    use std::os::unix::fs::symlink;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-local-root-{unique}"));
    let outside = std::env::temp_dir().join(format!("adocweave-local-outside-{unique}"));
    std::fs::create_dir_all(&root).expect("root");
    std::fs::create_dir_all(&outside).expect("outside");
    std::fs::write(outside.join("target.adoc"), "outside\n").expect("outside target");
    symlink(&outside, root.join("escape")).expect("symlink");
    let document = root.join("root.adoc");
    std::fs::write(
        &document,
        "xref:escape/target.adoc[first]\nxref:escape/target.adoc[second]\n",
    )
    .expect("source");

    let output = adocweave()
        .args([
            "check",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "--format",
            "json",
            document.to_str().expect("UTF-8 document"),
        ])
        .output()
        .expect("local target check");
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    assert!(!output.status.success());
    assert_eq!(diagnostics.as_array().expect("array").len(), 2);
    assert_eq!(diagnostics[0]["code"], "local-target-outside-root");
    assert_eq!(diagnostics[0]["line"], 1);
    assert_eq!(diagnostics[1]["line"], 2);

    std::fs::remove_dir_all(root).expect("root cleanup");
    std::fs::remove_dir_all(outside).expect("outside cleanup");
}

#[test]
fn local_target_check_uses_the_explicit_project_root_for_parent_targets() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let parent = std::env::temp_dir().join(format!("adocweave-local-parent-{unique}"));
    let project = parent.join("project");
    let docs = project.join("docs");
    std::fs::create_dir_all(&docs).expect("docs");
    std::fs::write(project.join("asset.png"), "asset").expect("project asset");
    std::fs::write(parent.join("secret.png"), "secret").expect("outside asset");
    std::fs::write(
        docs.join("root.adoc"),
        "image::../asset.png[]\nimage::../../secret.png[]\n",
    )
    .expect("source");

    let output = adocweave()
        .current_dir(&project)
        .args([
            "check",
            "--project-root",
            ".",
            "--format",
            "json",
            "docs/root.adoc",
        ])
        .output()
        .expect("local target check");
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    let local = diagnostics
        .as_array()
        .expect("array")
        .iter()
        .filter(|diagnostic| {
            diagnostic["code"]
                .as_str()
                .is_some_and(|code| code.starts_with("local-target-"))
        })
        .collect::<Vec<_>>();
    assert!(!output.status.success());
    assert_eq!(
        local.len(),
        1,
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(local[0]["code"], "local-target-outside-root");
    assert_eq!(local[0]["target"], "../../secret.png");

    std::fs::remove_dir_all(parent).expect("cleanup");
}

#[test]
fn format_check_is_non_mutating_and_reports_needed_changes() {
    let formatted = run_with_stdin(&["format", "--check", "-"], b"clean\n");
    let formatted_crlf = run_with_stdin(&["format", "--check", "-"], b"clean\r\n");
    let formatted_without_final_newline = run_with_stdin(&["format", "--check", "-"], b"clean");
    let unformatted = run_with_stdin(&["format", "--check", "-"], b"dirty  \n");

    assert!(formatted.status.success());
    assert!(formatted.stdout.is_empty());
    assert!(formatted_crlf.status.success());
    assert!(formatted_crlf.stdout.is_empty());
    assert!(formatted_without_final_newline.status.success());
    assert!(formatted_without_final_newline.stdout.is_empty());
    assert!(!unformatted.status.success());
    assert!(unformatted.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unformatted.stderr).contains("not formatted"));
}

#[test]
fn symbols_command_emits_heading_hierarchy_as_json() {
    let output = run_with_stdin(&["symbols", "-"], b"= Title\n\n== Section\n=== Child\n");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.contains("\"name\":\"Title\""));
    assert!(stdout.contains("\"name\":\"Section\""));
    assert!(stdout.contains("\"name\":\"Child\""));
}

#[test]
fn release_fixture_works_across_convert_check_and_format() {
    let source = include_bytes!("../../../fixtures/release/core.adoc");
    let expected_html = include_bytes!("../../../fixtures/release/core.html");

    let converted = run_with_stdin(&["convert", "-"], source);
    let checked = run_with_stdin(&["check", "--format", "json", "-"], source);
    let formatted = run_with_stdin(&["format", "-"], source);

    assert!(converted.status.success());
    assert_eq!(converted.stdout, expected_html);
    assert!(converted.stderr.is_empty());
    assert!(checked.status.success());
    assert_eq!(checked.stdout, b"[]");
    assert!(checked.stderr.is_empty());
    assert!(formatted.status.success());
    assert_eq!(formatted.stdout, source);
    assert!(formatted.stderr.is_empty());
}

#[test]
fn local_includes_resolve_by_default_and_are_deterministic() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/includes/root.adoc"
    );
    let expected = include_bytes!("../../../fixtures/includes/root.html");

    let disabled = adocweave()
        .args(["convert", "--no-include", root])
        .output()
        .expect("conversion without includes");
    assert!(disabled.status.success());
    assert!(
        !disabled
            .stdout
            .windows("After.".len())
            .any(|value| value == b"After.")
    );

    let first = adocweave()
        .args(["convert", root])
        .output()
        .expect("included conversion");
    let second = adocweave()
        .args(["convert", root])
        .output()
        .expect("repeated conversion");
    let symbols = adocweave()
        .args(["symbols", root])
        .output()
        .expect("included symbols");
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert_eq!(first.stdout, expected);
    assert_eq!(second.stdout, first.stdout);
    assert!(String::from_utf8_lossy(&symbols.stdout).contains("Included section"));

    let conflicting = adocweave()
        .args(["convert", "--include", "--no-include", root])
        .output()
        .expect("conflicting options");
    assert_eq!(conflicting.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&conflicting.stderr);
    assert!(stderr.contains("--include"));
    assert!(stderr.contains("--no-include"));
}

#[test]
fn standard_input_converts_without_a_base_directory_but_still_reports_an_explicit_request() {
    let source = b"include::part.adoc[]\n";

    let default = run_with_stdin(&["convert", "-"], source);
    assert!(
        default.status.success(),
        "{}",
        String::from_utf8_lossy(&default.stderr)
    );

    let requested = run_with_stdin(&["convert", "--include", "-"], source);
    assert_eq!(requested.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&requested.stderr)
            .contains("--include with standard input requires --stdin-base")
    );
}

#[test]
fn include_loader_follows_runtime_attributes_and_skips_inactive_candidates() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-runtime-include-{unique}"));
    std::fs::create_dir_all(&root).expect("directory");
    std::fs::write(
        root.join("root.adoc"),
        "\
:part: first
:literal: retained \\
include::not-a-request.adoc[]
include::{part}.adoc[]
include::{next}.adoc[]
ifdef::missing[]
include::inactive.adoc[]
endif::[]
",
    )
    .expect("root source");
    std::fs::write(root.join("first.adoc"), ":next: second\nfirst\n").expect("first include");
    std::fs::write(root.join("second.adoc"), "second\n").expect("second include");

    let output = adocweave()
        .args([
            "convert",
            "--include",
            root.join("root.adoc").to_str().expect("UTF-8 path"),
        ])
        .output()
        .expect("conversion");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let html = String::from_utf8(output.stdout).expect("UTF-8 HTML");
    assert!(html.contains("first"));
    assert!(html.contains("second"));
    assert!(!html.contains("inactive"));

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn local_include_with_literal_url_suffix_uses_the_shared_fixture() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/includes/literal-suffix-root.adoc"
    );
    let project_root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let output = adocweave()
        .args([
            "check",
            "--include",
            "--project-root",
            project_root,
            "--format",
            "json",
            root,
        ])
        .output()
        .expect("literal-suffix include check");

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(output.stdout, b"[]");
    assert!(output.stderr.is_empty());
}

#[test]
fn file_input_rejects_stdin_base() {
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/includes/root.adoc"
    );
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/includes/parts");
    let project_root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let output = adocweave()
        .args([
            "check",
            "--include",
            "--stdin-base",
            base,
            "--project-root",
            project_root,
            "--format",
            "json",
            root,
        ])
        .output()
        .expect("separate include base check");

    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("--stdin-base can be used only with standard input")
    );
}

#[test]
fn stdin_include_requires_a_base_and_rejects_traversal() {
    let missing_base = run_with_stdin(&["convert", "--include", "-"], b"text\n");
    assert!(!missing_base.status.success());
    assert!(String::from_utf8_lossy(&missing_base.stderr).contains("requires --stdin-base"));

    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/includes");
    let traversal = run_with_stdin(
        &["convert", "--include", "--stdin-base", base, "-"],
        b"include::../plain/basic.adoc[]\n",
    );
    assert!(!traversal.status.success());
    assert!(String::from_utf8_lossy(&traversal.stderr).contains("unsafe include target"));

    let missing = run_with_stdin(
        &["format", "--include", "--stdin-base", base, "-"],
        b"include::missing.adoc[]\n",
    );
    assert!(
        !missing.status.success(),
        "format validates the include tree"
    );
}

#[test]
fn convert_and_check_reject_a_missing_include_without_partial_output() {
    let base = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/includes");
    for command in ["convert", "check"] {
        let output = run_with_stdin(
            &[command, "--include", "--stdin-base", base, "-"],
            b"include::missing.adoc[]\n",
        );
        assert_eq!(output.status.code(), Some(1), "{command}");
        assert!(output.stdout.is_empty(), "{command}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("missing.adoc"),
            "{command}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn stdin_and_include_share_the_project_retained_and_total_byte_boundary() {
    let root = tempfile::tempdir().expect("root");
    let source = b"include::part.adoc[]\n";
    let include = b"part";
    std::fs::write(root.path().join("part.adoc"), include).expect("include");
    let total = source.len() + include.len();
    let config = root.path().join(".adocweave.json");
    let run = |max_files: usize, limit: usize| {
        std::fs::write(
            &config,
            serde_json::json!({"schemaVersion": 3, "project": {"resources": {"include": true, "roots": ["."], "maxFiles": max_files, "maxTotalBytes": limit, "maxResourceBytes": limit}}}).to_string(),
        )
        .expect("configuration");
        let mut child = adocweave()
            .current_dir(root.path())
            .args(["check", "--stdin-base", ".", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("command");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(source)
            .expect("input");
        child.wait_with_output().expect("output")
    };

    let accepted = run(2, total);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    let rejected = run(2, total - 1);
    assert_eq!(rejected.status.code(), Some(4));
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("byte limit"),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
    let rejected = run(1, total);
    assert!(!rejected.status.success());
    assert!(
        String::from_utf8_lossy(&rejected.stderr).contains("file limit"),
        "{}",
        String::from_utf8_lossy(&rejected.stderr)
    );
}

#[test]
fn include_check_projects_diagnostics_to_the_resource_file() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-{unique}"));
    std::fs::create_dir_all(&root).expect("directory");
    let document = root.join("root.adoc");
    let part = root.join("part.adoc");
    std::fs::write(&document, "include::part.adoc[]\n").expect("root source");
    std::fs::write(&part, "bad \n本文xref:guide.adoc[Guide]\n").expect("part source");

    let human = adocweave()
        .args(["check", "--include", document.to_str().expect("UTF-8 path")])
        .output()
        .expect("human check");
    let json = adocweave()
        .args([
            "check",
            "--include",
            "--format",
            "json",
            document.to_str().expect("UTF-8 path"),
        ])
        .output()
        .expect("JSON check");
    let opt_in = adocweave()
        .args([
            "check",
            "--include",
            "--enable-rule",
            "macro-boundary",
            "--format",
            "json",
            document.to_str().expect("UTF-8 path"),
        ])
        .output()
        .expect("opt-in JSON check");
    assert!(human.status.success());
    assert!(
        String::from_utf8_lossy(&human.stdout)
            .contains("include:part.adoc:1:4: warning[trailing-whitespace]")
    );
    let value: serde_json::Value = serde_json::from_slice(&json.stdout).expect("JSON diagnostics");
    assert_eq!(value[0]["sourceId"], "include:part.adoc");
    assert!(
        !value
            .as_array()
            .expect("diagnostics")
            .iter()
            .any(|diagnostic| diagnostic["code"] == "macro-boundary")
    );
    let opt_in: serde_json::Value =
        serde_json::from_slice(&opt_in.stdout).expect("opt-in JSON diagnostics");
    let boundary = opt_in
        .as_array()
        .expect("diagnostics")
        .iter()
        .find(|diagnostic| diagnostic["code"] == "macro-boundary")
        .expect("macro-boundary diagnostic");
    assert_eq!(boundary["sourceId"], "include:part.adoc");
    assert_eq!(boundary["range"]["start"], 11);
    assert_eq!(boundary["range"]["end"], 15);

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn local_target_check_shares_include_resolution_and_honors_optional() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-local-include-{unique}"));
    let docs = root.join("docs");
    std::fs::create_dir_all(&docs).expect("directory");
    let document = docs.join("root.adoc");
    std::fs::write(
        &document,
        "include::../part.adoc[]\ninclude::missing-part.adoc[]\ninclude::optional.adoc[optional]\n",
    )
    .expect("root source");
    std::fs::write(
        root.join("part.adoc"),
        "xref:missing.adoc#section[missing]\n",
    )
    .expect("part source");

    let output = adocweave()
        .args([
            "check",
            "--include",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "--format",
            "json",
            document.to_str().expect("UTF-8 document"),
        ])
        .output()
        .expect("local include check");

    assert!(!output.status.success());
    assert!(output.stderr.is_empty());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    assert_eq!(
        diagnostics
            .as_array()
            .expect("array")
            .iter()
            .filter(|value| value["code"] == "local-target-missing")
            .count(),
        2
    );
    assert!(diagnostics.as_array().expect("array").iter().any(|value| {
        value["sourceId"] == "include:part.adoc"
            && value["target"] == "missing.adoc"
            && value["range"]["end"].as_u64().expect("end")
                - value["range"]["start"].as_u64().expect("start")
                == "missing.adoc".len() as u64
    }));

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn local_target_diagnostic_ids_include_the_fixture_source() {
    let document = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/local-target/diagnostic-id/root.adoc"
    );
    let project_root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/local-target/diagnostic-id"
    );
    let output = adocweave()
        .args([
            "check",
            "--include",
            "--project-root",
            project_root,
            "--format",
            "json",
            document,
        ])
        .output()
        .expect("diagnostic identity check");

    assert!(!output.status.success());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    let missing = diagnostics
        .as_array()
        .expect("array")
        .iter()
        .filter(|diagnostic| diagnostic["code"] == "local-target-missing")
        .collect::<Vec<_>>();
    assert_eq!(missing.len(), 2);
    assert_ne!(missing[0]["id"], missing[1]["id"]);
    assert_ne!(missing[0]["sourceId"], missing[1]["sourceId"]);
}

#[test]
fn local_target_check_reports_include_read_failures() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-local-read-{unique}"));
    std::fs::create_dir_all(&root).expect("directory");
    let document = root.join("root.adoc");
    std::fs::write(
        &document,
        "include::invalid.adoc[]\ninclude::http//bad.adoc[]\n",
    )
    .expect("root source");
    std::fs::write(root.join("invalid.adoc"), [0xff]).expect("invalid UTF-8");
    std::fs::create_dir_all(root.join("http")).expect("incomplete target directory");
    std::fs::write(
        root.join("http/bad.adoc"),
        "xref:nested-missing.adoc[nested]\n",
    )
    .expect("incomplete target file");

    let output = adocweave()
        .args([
            "check",
            "--include",
            "--project-root",
            root.to_str().expect("UTF-8 root"),
            "--format",
            "json",
            document.to_str().expect("UTF-8 document"),
        ])
        .output()
        .expect("local include check");
    assert!(!output.status.success());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    assert!(diagnostics.as_array().expect("array").iter().any(|value| {
        value["code"] == "local-target-unverifiable" && value["target"] == "invalid.adoc"
    }));
    assert!(
        diagnostics
            .as_array()
            .expect("array")
            .iter()
            .any(|value| value["target"] == "http//bad.adoc")
    );
    assert!(
        !diagnostics
            .as_array()
            .expect("array")
            .iter()
            .any(|value| value["target"] == "nested-missing.adoc")
    );

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[cfg(unix)]
#[test]
fn include_provider_rejects_a_symlink_escape() {
    use std::os::unix::fs::symlink;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-root-{unique}"));
    let outside = std::env::temp_dir().join(format!("adocweave-outside-{unique}.adoc"));
    std::fs::create_dir_all(&root).expect("directory");
    std::fs::write(&outside, "outside\n").expect("outside source");
    std::fs::write(root.join("root.adoc"), "include::escape.adoc[]\n").expect("root source");
    symlink(&outside, root.join("escape.adoc")).expect("symlink");

    let output = adocweave()
        .args([
            "convert",
            "--include",
            root.join("root.adoc").to_str().expect("UTF-8 path"),
        ])
        .output()
        .expect("conversion");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("outside configured roots"));

    std::fs::remove_dir_all(root).expect("cleanup root");
    std::fs::remove_file(outside).expect("cleanup outside");
}

#[cfg(unix)]
#[test]
fn include_diagnostics_use_logical_ids_for_canonical_file_aliases() {
    use std::os::unix::fs::symlink;

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("adocweave-alias-{unique}"));
    std::fs::create_dir_all(&root).expect("directory");
    let document = root.join("root.adoc");
    std::fs::write(&document, "include::part.adoc[]\ninclude::alias.adoc[]\n")
        .expect("root source");
    std::fs::write(root.join("part.adoc"), "bad \n").expect("part source");
    symlink("part.adoc", root.join("alias.adoc")).expect("inside alias");

    let output = adocweave()
        .args([
            "check",
            "--include",
            "--format",
            "json",
            document.to_str().expect("UTF-8 document"),
        ])
        .output()
        .expect("alias check");
    assert!(output.status.success());
    let diagnostics: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("JSON diagnostics");
    let source_ids = diagnostics
        .as_array()
        .expect("diagnostics")
        .iter()
        .filter(|diagnostic| diagnostic["code"] == "trailing-whitespace")
        .map(|diagnostic| diagnostic["sourceId"].as_str().expect("source ID"))
        .collect::<Vec<_>>();
    assert_eq!(source_ids, ["include:part.adoc", "include:alias.adoc"]);
    assert!(
        source_ids
            .iter()
            .all(|source_id| !source_id.contains(root.to_str().expect("UTF-8 root")))
    );

    std::fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn complete_conversion_embeds_validated_stylesheets_in_order() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let css = std::env::temp_dir().join(format!("adocweave-css-{unique}.css"));
    std::fs::write(&css, "p { color: red; }\n").expect("css source");

    let output = run_with_stdin(
        &[
            "convert",
            "--complete",
            "--css",
            css.to_str().expect("UTF-8 path"),
            "--css-url",
            "https://example.com/theme.css",
            "-",
        ],
        b"paragraph\n",
    );

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        concat!(
            "<!doctype html>\n",
            "<html lang=\"\">\n",
            "<head>\n",
            "<meta charset=\"utf-8\">\n",
            "<title>AdocWeave document</title>\n",
            "<style>\n",
            "p { color: red; }\n",
            "</style>\n",
            "<link rel=\"stylesheet\" href=\"https://example.com/theme.css\">\n",
            "</head>\n",
            "<body>\n",
            "<p>paragraph</p>\n",
            "</body>\n",
            "</html>\n"
        )
    );

    std::fs::remove_file(css).expect("cleanup css");
}

#[test]
fn stylesheet_options_fail_closed() {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let evil = std::env::temp_dir().join(format!("adocweave-evil-{unique}.css"));
    std::fs::write(&evil, "p {}</style><script>alert(1)</script>").expect("css source");

    let breakout = run_with_stdin(
        &[
            "convert",
            "--complete",
            "--css",
            evil.to_str().expect("UTF-8 path"),
            "-",
        ],
        b"paragraph\n",
    );
    assert!(!breakout.status.success());
    assert!(breakout.stdout.is_empty());
    assert!(String::from_utf8_lossy(&breakout.stderr).contains("forbidden sequence"));

    let unsafe_url = run_with_stdin(
        &[
            "convert",
            "--complete",
            "--css-url",
            "javascript:alert(1)",
            "-",
        ],
        b"paragraph\n",
    );
    assert!(!unsafe_url.status.success());
    assert!(unsafe_url.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unsafe_url.stderr).contains("not allowed by the URL policy"));

    let fragment_css = run_with_stdin(
        &["convert", "--css-url", "https://example.com/theme.css", "-"],
        b"paragraph\n",
    );
    assert!(!fragment_css.status.success());
    assert!(String::from_utf8_lossy(&fragment_css.stderr).contains("require --complete"));

    std::fs::remove_file(evil).expect("cleanup css");
}

/// A document written for the terminal: a title, a section, a list, and a
/// table, which together exercise the layout the reader sees.
const VIEW_DOCUMENT: &str = "= Title\n\n== Section\n\n* one\n* two\n\n|===\n|a |b\n|===\n";

fn view_root() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("document.adoc"), VIEW_DOCUMENT).expect("document");
    root
}

/// Removes every escape sequence, so the text of a colored run can be compared
/// with the text of a plain one.
fn without_escapes(text: &str) -> String {
    let mut plain = String::new();
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\u{1b}' {
            plain.push(character);
            continue;
        }
        for character in characters.by_ref() {
            if character == 'm' {
                break;
            }
        }
    }
    plain
}

#[test]
fn view_lays_a_document_out_and_adds_no_escapes_when_the_output_is_not_a_terminal() {
    let root = view_root();

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "document.adoc"])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.starts_with("Title\n═════\n"), "{stdout}");
    assert!(stdout.contains("• one"), "{stdout}");
    assert!(stdout.contains("┌───┬───┐"), "{stdout}");
    assert!(!stdout.contains('\u{1b}'), "{stdout}");
}

#[test]
fn view_wraps_at_the_requested_width() {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(
        root.path().join("document.adoc"),
        "one two three four five six seven eight nine ten\n",
    )
    .expect("document");

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "--width", "20", "document.adoc"])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    for line in stdout.lines() {
        assert!(line.chars().count() <= 20, "{line}");
    }
    assert!(stdout.lines().count() > 1, "{stdout}");
}

/// The colored output differs from the plain one only in its escape sequences.
#[test]
fn view_colors_on_request_and_changes_nothing_else() {
    let root = view_root();

    let colored = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "always", "document.adoc"])
        .output()
        .expect("command");
    let plain = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "never", "document.adoc"])
        .output()
        .expect("command");

    let colored = String::from_utf8_lossy(&colored.stdout);
    let plain = String::from_utf8_lossy(&plain.stdout);
    assert!(colored.contains("\u{1b}["), "{colored}");
    assert!(!plain.contains('\u{1b}'), "{plain}");
    assert_eq!(without_escapes(&colored), plain);
}

/// `NO_COLOR` is a reader's standing decision, and `--color auto` follows it.
/// An explicit `--color always` is the decision for this run and wins.
#[test]
fn view_respects_no_color_unless_color_was_asked_for() {
    let root = view_root();

    let automatic = adocweave()
        .current_dir(root.path())
        .env("NO_COLOR", "1")
        .args(["view", "--color", "always", "document.adoc"])
        .output()
        .expect("command");
    let requested = adocweave()
        .current_dir(root.path())
        .env("NO_COLOR", "1")
        .args(["view", "--color", "auto", "document.adoc"])
        .output()
        .expect("command");

    assert!(String::from_utf8_lossy(&automatic.stdout).contains('\u{1b}'));
    assert!(!String::from_utf8_lossy(&requested.stdout).contains('\u{1b}'));
}

#[test]
fn view_reads_standard_input() {
    let output = run_with_stdin(&["view", "-"], b"= Title\n\ntext\n");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.starts_with("Title\n"), "{stdout}");
}

#[test]
fn view_rejects_a_width_it_cannot_lay_text_out_for() {
    for width in ["0", "abc", "5000"] {
        let output = adocweave()
            .args(["view", "--width", width, "-"])
            .output()
            .expect("command");

        assert_eq!(output.status.code(), Some(2), "{width}");
    }
}

/// Reading is done one document at a time, so a directory of several is a
/// usage error rather than a pile of pages run together.
#[test]
fn view_requires_exactly_one_input() {
    let root = view_root();
    std::fs::write(root.path().join("second.adoc"), VIEW_DOCUMENT).expect("second document");

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "."])
        .output()
        .expect("command");

    assert_eq!(output.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("exactly one input"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Reading the first lines of a long document is what `| head` does, and
/// closing the output early is not a failure.
#[test]
fn output_whose_reader_stops_early_is_not_a_failure() {
    let root = tempfile::tempdir().expect("root");
    let long = "paragraph\n\n".repeat(20_000);
    std::fs::write(root.path().join("document.adoc"), &long).expect("document");

    let mut child = adocweave()
        .current_dir(root.path())
        .args(["view", "document.adoc"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the adocweave binary should start");
    drop(child.stdout.take());
    let status = child.wait().expect("the adocweave binary should exit");

    assert!(status.success(), "{status:?}");
}

/// Output read on a screen goes through the pager, which is where the reader
/// pages through anything else they read.
#[test]
fn view_hands_its_output_to_the_pager_the_reader_named() {
    let root = view_root();

    let output = adocweave()
        .current_dir(root.path())
        .env_remove("NO_COLOR")
        .env("PAGER", "cat")
        .args(["view", "--pager", "always", "document.adoc"])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success());
    assert!(stdout.starts_with('\u{1b}'), "{stdout}");
    assert!(without_escapes(&stdout).starts_with("Title\n"), "{stdout}");
}

/// A pager that cannot be started leaves the reader with the page itself,
/// which is what they would have had without one.
#[test]
fn view_writes_the_page_itself_when_no_pager_can_be_started() {
    let root = view_root();

    let output = adocweave()
        .current_dir(root.path())
        .env("PAGER", "adocweave-has-no-such-pager")
        .args([
            "view",
            "--pager",
            "always",
            "--color",
            "never",
            "document.adoc",
        ])
        .output()
        .expect("command");

    assert!(output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stdout).starts_with("Title\n"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// `PAGER` set to nothing asks for no pager at all.
#[test]
fn view_uses_no_pager_when_the_reader_named_none() {
    let root = view_root();

    let output = adocweave()
        .current_dir(root.path())
        .env("PAGER", "")
        .args([
            "view",
            "--pager",
            "always",
            "--color",
            "never",
            "document.adoc",
        ])
        .output()
        .expect("command");

    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("Title\n"));
}

/// Output that is not read on a screen is written as it stands, whatever the
/// reader set `PAGER` to.
#[test]
fn view_writes_to_a_pipe_without_a_pager() {
    let root = view_root();

    let paged = adocweave()
        .current_dir(root.path())
        .env("PAGER", "cat")
        .args(["view", "document.adoc"])
        .output()
        .expect("command");
    let plain = adocweave()
        .current_dir(root.path())
        .args(["view", "--pager", "never", "document.adoc"])
        .output()
        .expect("command");

    assert_eq!(paged.stdout, plain.stdout);
    assert!(!String::from_utf8_lossy(&paged.stdout).contains('\u{1b}'));
}

/// A page handed to a pager is still plain when the reader asked for no color.
#[test]
fn a_paged_page_stays_plain_when_the_reader_asked_for_no_color() {
    let root = view_root();

    let output = adocweave()
        .current_dir(root.path())
        .env("PAGER", "cat")
        .env("NO_COLOR", "1")
        .args(["view", "--pager", "always", "document.adoc"])
        .output()
        .expect("command");

    assert!(!String::from_utf8_lossy(&output.stdout).contains('\u{1b}'));
}

const LINK_DOCUMENT: &str = "See https://example.com[the site] and link:local.html[a page].\n";

fn link_root() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("links.adoc"), LINK_DOCUMENT).expect("document");
    root
}

/// A terminal that can lead the reader to an address is given it, and the text
/// is no longer followed by the address written out.
#[test]
fn view_writes_links_a_terminal_can_follow() {
    let root = link_root();

    let output = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--hyperlinks",
            "always",
            "--color",
            "never",
            "links.adoc",
        ])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        stdout.contains("\u{1b}]8;;https://example.com\u{1b}\\the site\u{1b}]8;;\u{1b}\\"),
        "{stdout:?}"
    );
    assert!(!stdout.contains("(https://example.com)"), "{stdout:?}");
}

/// An address the terminal will not follow is still written out, because it
/// would otherwise be lost.
#[test]
fn an_address_no_terminal_will_follow_is_still_written() {
    let root = link_root();

    let output = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--hyperlinks",
            "always",
            "--color",
            "never",
            "links.adoc",
        ])
        .output()
        .expect("command");

    assert!(
        String::from_utf8_lossy(&output.stdout).contains("a page (local.html)"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// Output that is not read on a screen keeps the address written out, which is
/// what a reader of a pipe or a file can use.
#[test]
fn view_writes_addresses_where_no_terminal_reads_them() {
    let root = link_root();

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "links.adoc"])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        stdout.contains("the site (https://example.com)"),
        "{stdout}"
    );
    assert!(!stdout.contains("\u{1b}]8"), "{stdout:?}");
}

/// Whether a link can be followed and whether the page has color are two
/// questions, and each is answered on its own.
#[test]
fn followable_links_do_not_depend_on_color() {
    let root = link_root();

    let output = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--hyperlinks",
            "always",
            "--color",
            "always",
            "links.adoc",
        ])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        stdout.contains("\u{1b}]8;;https://example.com"),
        "{stdout:?}"
    );
    assert!(stdout.contains("\u{1b}["), "{stdout:?}");
}

#[test]
fn view_writes_no_followable_links_when_the_reader_asked_for_none() {
    let root = link_root();

    let output = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--hyperlinks",
            "never",
            "--color",
            "never",
            "links.adoc",
        ])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(!stdout.contains("\u{1b}]8"), "{stdout:?}");
    assert!(
        stdout.contains("the site (https://example.com)"),
        "{stdout}"
    );
}

/// A palette written for a light background differs from the one written for a
/// dark one, and the reader can say which they read on.
#[test]
fn view_shows_the_page_in_the_palette_the_reader_named() {
    let root = view_root();

    let dark = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--color",
            "always",
            "--theme",
            "dark",
            "document.adoc",
        ])
        .output()
        .expect("command");
    let light = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--color",
            "always",
            "--theme",
            "light",
            "document.adoc",
        ])
        .output()
        .expect("command");

    let dark = String::from_utf8_lossy(&dark.stdout);
    let light = String::from_utf8_lossy(&light.stdout);
    assert!(dark.starts_with("\u{1b}[1;36mTitle"), "{dark:?}");
    assert!(light.starts_with("\u{1b}[1;34mTitle"), "{light:?}");
    assert_eq!(without_escapes(&dark), without_escapes(&light));
}

/// The project says what the palette is when the reader does not, and a color
/// chosen for one role stands over both.
#[test]
fn a_project_can_choose_the_palette_and_the_color_of_a_role() {
    let root = view_root();
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"terminal":{"theme":"light","colors":{"heading":"bright-magenta"}}}}"#,
    )
    .expect("configuration");

    let configured = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "always", "document.adoc"])
        .output()
        .expect("command");
    let named = adocweave()
        .current_dir(root.path())
        .args([
            "view",
            "--color",
            "always",
            "--theme",
            "dark",
            "document.adoc",
        ])
        .output()
        .expect("command");

    let configured = String::from_utf8_lossy(&configured.stdout);
    assert!(configured.contains("\u{1b}[1;34mTitle"), "{configured:?}");
    assert!(configured.contains("\u{1b}[1;95mSection"), "{configured:?}");
    // The command line has the last word about the palette, and the color
    // chosen for the role still stands.
    let named = String::from_utf8_lossy(&named.stdout);
    assert!(named.contains("\u{1b}[1;36mTitle"), "{named:?}");
    assert!(named.contains("\u{1b}[1;95mSection"), "{named:?}");
}

/// A color chosen for a role that does not exist would silently do nothing, so
/// it is reported like any other configuration error.
#[test]
fn a_color_for_a_role_that_does_not_exist_is_reported() {
    let root = view_root();
    std::fs::write(
        root.path().join(".adocweave.json"),
        r#"{"schemaVersion":3,"project":{"terminal":{"colors":{"heading-1":"blue"}}}}"#,
    )
    .expect("configuration");

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "document.adoc"])
        .output()
        .expect("command");

    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("terminal.colors.heading-1"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const CODE_DOCUMENT: &str = "\
[source,rust]
----
// a comment
fn main() {
    let value = \"text\";
}
----

[source,no-such-language]
----
plain code
----
";

fn code_root() -> tempfile::TempDir {
    let root = tempfile::tempdir().expect("root");
    std::fs::write(root.path().join("code.adoc"), CODE_DOCUMENT).expect("document");
    root
}

/// Code is colored by the language the author named, so a comment, a keyword,
/// and a string can be told apart while scanning a listing.
#[test]
fn view_colors_code_by_the_language_the_document_names() {
    let root = code_root();

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "always", "--width", "50", "code.adoc"])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(stdout.contains("\u{1b}[90m// a comment"), "{stdout:?}");
    assert!(stdout.contains("\u{1b}[36mfn"), "{stdout:?}");
    assert!(stdout.contains("\u{1b}[33m\"text\""), "{stdout:?}");
}

/// A language these rules do not know keeps the one color a code block has,
/// which is what the reader saw before.
#[test]
fn code_in_a_language_that_is_not_known_keeps_one_color() {
    let root = code_root();

    let output = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "always", "--width", "50", "code.adoc"])
        .output()
        .expect("command");
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(stdout.contains("\u{1b}[32mplain code"), "{stdout:?}");
}

/// Coloring code changes nothing about the text or the layout.
#[test]
fn colored_code_reads_as_the_same_text() {
    let root = code_root();

    let colored = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "always", "--width", "50", "code.adoc"])
        .output()
        .expect("command");
    let plain = adocweave()
        .current_dir(root.path())
        .args(["view", "--color", "never", "--width", "50", "code.adoc"])
        .output()
        .expect("command");

    assert_eq!(
        without_escapes(&String::from_utf8_lossy(&colored.stdout)),
        String::from_utf8_lossy(&plain.stdout)
    );
}

#[test]
fn code_is_not_colored_when_the_page_has_no_color() {
    let root = code_root();

    let output = adocweave()
        .current_dir(root.path())
        .env("NO_COLOR", "1")
        .args(["view", "--width", "50", "code.adoc"])
        .output()
        .expect("command");

    assert!(!String::from_utf8_lossy(&output.stdout).contains('\u{1b}'));
}

#[test]
fn automatic_links_in_a_pager_respect_the_terminal() {
    let root = link_root();
    for (term, enabled) in [("xterm", true), ("dumb", false)] {
        let output = adocweave()
            .current_dir(root.path())
            .env("PAGER", "cat")
            .env("TERM", term)
            .args([
                "view",
                "--pager",
                "always",
                "--color",
                "never",
                "links.adoc",
            ])
            .output()
            .expect("command");
        assert!(output.status.success());
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert_eq!(
            stdout.contains("\u{1b}]8;;https://example.com"),
            enabled,
            "{term}: {stdout:?}"
        );
        assert_eq!(
            stdout.contains("the site (https://example.com)"),
            !enabled,
            "{term}: {stdout:?}"
        );
    }
}
