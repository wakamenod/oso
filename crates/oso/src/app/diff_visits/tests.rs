//! Tests of the look for a diff's file: the first place that is a regular file, cleaned.
//!
//! Must not depend on: the app or the UI; only the disk of a scratch directory.

use std::fs;
use std::path::{Path, PathBuf};

use super::first_file;

/// An empty directory of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-diff-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.canonicalize().unwrap()
}

#[test]
fn the_first_regular_file_wins_and_a_directory_or_nothing_is_passed() {
    let dir = scratch("first");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/a.rs"), "fn main() {}\n").unwrap();
    fs::create_dir_all(dir.join("b/src/a.rs")).unwrap();
    let candidates = [
        dir.join("missing/src/a.rs"),
        dir.join("b/src/a.rs"),
        dir.join("src/a.rs"),
    ];
    assert_eq!(first_file(&candidates), Some(dir.join("src/a.rs")));
    assert_eq!(first_file(&candidates[..2]), None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_path_that_goes_up_is_cleaned_and_opened_as_written() {
    let dir = scratch("up");
    fs::create_dir_all(dir.join("patches")).unwrap();
    fs::write(dir.join("a.rs"), "").unwrap();
    let up = dir.join("patches/../a.rs");
    assert_eq!(first_file(&[up]), Some(dir.join("a.rs")));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_path_on_another_computer_is_never_looked_at() {
    let far = if cfg!(windows) {
        Path::new(r"\\host\share\a.rs")
    } else {
        Path::new("//host/share/a.rs")
    };
    assert_eq!(first_file(&[far.to_path_buf()]), None);
}
