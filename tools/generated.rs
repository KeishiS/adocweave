//! Helpers shared by the schema and declaration tests. Validation never writes
//! to the checkout. Only the ignored update tests replace a tracked artifact.
use std::fs;
use std::path::Path;

pub fn check(relative: &str, expected: &str) {
    let actual = fs::read_to_string(root().join(relative))
        .unwrap_or_else(|error| panic!("cannot read {relative}: {error}. Run makers generate"));
    assert_eq!(
        actual.replace("\r\n", "\n"),
        expected,
        "{relative} is out of date. Run makers generate"
    );
}

pub fn update(relative: &str, text: &str) {
    let path = root().join(relative);
    let staging = tempfile::tempdir_in(path.parent().unwrap()).unwrap();
    let staged = staging.path().join("finished");
    fs::write(&staged, text).unwrap();
    fs::rename(staged, path).unwrap();
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}
