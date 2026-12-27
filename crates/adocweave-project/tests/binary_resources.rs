use std::fs;

use adocweave_core::{CancellationToken, NeverCancel};
use adocweave_project::{ProjectAuthority, ProjectObservationKind, ProjectResourceLimits};

#[test]
fn missing_binary_resource_retains_a_confined_creation_repair_candidate() {
    let temporary_root = tempfile::tempdir().unwrap();
    let root = temporary_root.path().canonicalize().unwrap();
    let path = root.join("missing.svg");
    let authority = ProjectAuthority::open(&root, [root.clone()]).unwrap();
    let first = root.join("first.svg");
    fs::write(&first, "<svg/>").unwrap();
    let mut observed = Vec::new();
    let error = authority
        .read_binary_resources(
            std::slice::from_ref(&root),
            &[path.clone(), first.clone()],
            ProjectResourceLimits::default(),
            &NeverCancel,
            &mut observed,
        )
        .unwrap_err();
    let candidate = error.repair_candidate().unwrap();
    assert_eq!(candidate.path, path);
    assert_eq!(observed.len(), 2);
    assert_eq!(observed[0].path, first);
    assert_eq!(&observed[1], candidate);
    assert_eq!(
        candidate.kind,
        ProjectObservationKind::BinaryContentsNoSymlinks
    );
    let access = authority.observation_access();
    assert_eq!(
        access.observer().observe(&path, candidate.kind),
        candidate.observation
    );
    fs::write(&path, "<svg/>").unwrap();
    assert_ne!(
        access.observer().observe(&path, candidate.kind),
        candidate.observation
    );
}

#[test]
fn binary_observation_detects_same_size_changes_without_decoding_utf8() {
    let temporary_root = tempfile::tempdir().unwrap();
    let root = temporary_root.path().canonicalize().unwrap();
    let path = root.join("figure.png");
    fs::write(&path, [0, 1, 255]).unwrap();
    let authority = ProjectAuthority::open(&root, [root.clone()]).unwrap();
    let resource = authority
        .read_binary_resources(
            std::slice::from_ref(&root),
            std::slice::from_ref(&path),
            ProjectResourceLimits::default(),
            &NeverCancel,
            &mut Vec::new(),
        )
        .unwrap()
        .remove(0);
    let acquired = resource.observation();
    assert_eq!(
        acquired.kind,
        ProjectObservationKind::BinaryContentsNoSymlinks
    );
    let access = authority.observation_access();
    assert_eq!(
        access.observer().observe(&path, acquired.kind),
        acquired.observation
    );
    fs::write(&path, [0, 2, 255]).unwrap();
    assert_ne!(
        access.observer().observe(&path, acquired.kind),
        acquired.observation
    );
    fs::remove_file(&path).unwrap();
    assert_ne!(
        access.observer().observe(&path, acquired.kind),
        acquired.observation
    );
}

#[test]
fn selected_binary_reads_are_deduplicated_confined_and_bounded() {
    let temporary_root = tempfile::tempdir().unwrap();
    let temporary_outside = tempfile::tempdir().unwrap();
    let root = temporary_root.path().canonicalize().unwrap();
    let outside = temporary_outside.path().canonicalize().unwrap();
    fs::write(root.join("one.png"), [0, 1, 255]).unwrap();
    fs::write(root.join("two.png"), [2, 3, 254]).unwrap();
    fs::write(outside.join("private.png"), [9]).unwrap();
    let authority = ProjectAuthority::open(&root, [root.clone()]).unwrap();
    let limits = ProjectResourceLimits {
        max_files: 1,
        max_resource_bytes: 3,
        max_total_bytes: 3,
    };
    let path = root.join("one.png");
    let resources = authority
        .read_binary_resources(
            std::slice::from_ref(&root),
            &[path.clone(), path.clone()],
            limits,
            &NeverCancel,
            &mut Vec::new(),
        )
        .unwrap();
    assert!(
        authority
            .read_binary_resources(
                &[root.join("unused-private-root")],
                &[],
                limits,
                &NeverCancel,
                &mut Vec::new()
            )
            .unwrap()
            .is_empty()
    );
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0].bytes, [0, 1, 255]);
    assert_eq!(resources[0].sha256().len(), 64);
    assert!(
        authority
            .read_binary_resources(
                std::slice::from_ref(&root),
                &[path.clone(), root.join("two.png")],
                limits,
                &NeverCancel,
                &mut Vec::new()
            )
            .is_err()
    );
    assert!(
        authority
            .read_binary_resources(
                std::slice::from_ref(&root),
                std::slice::from_ref(&path),
                ProjectResourceLimits {
                    max_total_bytes: 2,
                    ..limits
                },
                &NeverCancel,
                &mut Vec::new()
            )
            .is_err()
    );
    assert!(
        authority
            .read_binary_resources(
                std::slice::from_ref(&root),
                &[outside.join("private.png")],
                limits,
                &NeverCancel,
                &mut Vec::new()
            )
            .is_err()
    );
    assert!(
        authority
            .read_binary_resources(
                std::slice::from_ref(&outside),
                &[outside.join("private.png")],
                limits,
                &NeverCancel,
                &mut Vec::new()
            )
            .is_err()
    );
    let cancellation = CancellationToken::new();
    cancellation.cancel();
    assert!(
        authority
            .read_binary_resources(
                std::slice::from_ref(&root),
                &[path],
                limits,
                &cancellation,
                &mut Vec::new()
            )
            .is_err()
    );
}

#[cfg(unix)]
#[test]
fn symbolic_link_binary_resources_never_use_outside_bytes() {
    use std::os::unix::fs::symlink;
    let temporary_root = tempfile::tempdir().unwrap();
    let temporary_outside = tempfile::tempdir().unwrap();
    let root = temporary_root.path().canonicalize().unwrap();
    let outside = temporary_outside.path().canonicalize().unwrap();
    fs::write(outside.join("private.png"), b"PRIVATE").unwrap();
    symlink(outside.join("private.png"), root.join("image.png")).unwrap();
    let authority = ProjectAuthority::open(&root, [root.clone()]).unwrap();
    assert!(
        authority
            .read_binary_resources(
                std::slice::from_ref(&root),
                &[root.join("image.png")],
                ProjectResourceLimits::default(),
                &NeverCancel,
                &mut Vec::new()
            )
            .is_err()
    );
}
