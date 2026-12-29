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
    let take =
        |project: &str, scheme: &str| BuildDir::take(&state, Path::new(project), scheme, On::Mac);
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
fn a_number_that_was_left_is_never_used_again() {
    let scratch = Scratch::new("preview-dir-note");
    let state = scratch.path().join("state");
    PrivateDir::open(&state).unwrap();
    let take = || BuildDir::take(&state, Path::new("/a/App"), "App", On::Mac).unwrap();
    let first = take();
    let (number, note) = (first.number, first.path().join(NOTE));
    first.begins().unwrap();
    // Another oso, or another window's drawing, gets none while this one builds.
    let other = BuildDir::take(&state, Path::new("/a/App"), "App", On::Mac);
    assert_eq!(other.unwrap_err(), IN_USE);
    first.same();
    drop(first);
    assert_eq!(take().number, number);
    take().begins().unwrap();
    assert_eq!(take().number, number + 1);

    // One that is lost or cut leads to none before, not even as many as there were since.
    let digits = number.to_string();
    let long = format!("{number:0>70}\n");
    let mut had = vec![number, number + 1];
    for bad in ["12", "", "\n", "x\n", "-4\n", "12\n\n", &digits, &long] {
        fs::write(&note, bad).unwrap();
        let next = take().number;
        assert!(next > had[had.len() - 1] && next > 1_000_000, "{bad:?}");
        had.push(next);
    }
    fs::write(&note, b"12\xff\n").unwrap();
    assert!(!had.contains(&take().number));
    fs::remove_file(&note).unwrap();
    assert!(!had.contains(&take().number));

    // A link is neither read nor written through.
    let other = scratch.file("other", b"12\n");
    std::os::unix::fs::symlink(&other, &note).unwrap();
    let linked = take();
    assert_ne!(linked.number, 12);
    linked.begins().unwrap();
    assert_eq!(fs::read_to_string(&other).unwrap(), "12\n");
    assert!(fs::symlink_metadata(&note).unwrap().is_file());
}

#[test]
fn ten_are_kept_for_fourteen_days() {
    assert_eq!(BUILDS.most, 10);
    assert_eq!(BUILDS.kept.unwrap().as_secs(), 14 * 24 * 60 * 60);
}
