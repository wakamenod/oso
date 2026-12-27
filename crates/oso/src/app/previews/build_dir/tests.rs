//! Tests in a scratch state directory.
//!
//! Must not depend on: oso's own state directory.

use std::fs;

use super::*;
use crate::saver::tests::Scratch;

#[test]
fn a_project_and_a_scheme_have_one_that_stays() {
    let scratch = Scratch::new("preview-dir-stays");
    let state = scratch.path().join("state");
    PrivateDir::open(&state).unwrap();
    let take = |project: &str, scheme: &str| BuildDir::take(&state, Path::new(project), scheme);
    let first = take("/a/App", "App").unwrap();
    let data = first.data();
    let others = [
        take("/a/App", "Other").unwrap(),
        take("/b/App", "App").unwrap(),
    ];
    assert!(others.iter().all(|other| other.data() != data));
    fs::write(first.copies.path().join("kept"), "").unwrap();
    assert_eq!(take("/a/App", "App").unwrap_err(), IN_USE);
    drop(first);
    let again = take("/a/App", "App").unwrap();
    assert_eq!(again.data(), data);
    assert!(again.copies.path().join("kept").is_file());
}

#[test]
fn ten_are_kept_for_fourteen_days() {
    assert_eq!(BUILDS.most, 10);
    assert_eq!(BUILDS.kept.unwrap().as_secs(), 14 * 24 * 60 * 60);
}
