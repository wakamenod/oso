//! Tests of the order a review lists its files in.
//!
//! Must not depend on: anything outside the review.

use std::cmp::Ordering;

use proptest::prelude::*;

use super::{FOLD_CASE, order, path_order};

/// `paths` sorted by `order` with names folded or not.
fn sorted<'a>(paths: &[&'a str], fold: bool) -> Vec<&'a str> {
    let mut paths = paths.to_vec();
    paths.sort_by(|a, b| order(a.as_bytes(), b.as_bytes(), fold));
    paths
}

/// A pull request's files as git and GitHub's API list them, bytewise.
const BYTEWISE: [&str; 28] = [
    "Justfile",
    "clippy.toml",
    "crates/oso-platform/AGENTS.md",
    "crates/oso-platform/Cargo.toml",
    "crates/oso-platform/src/lib.rs",
    "crates/oso-platform/src/process.rs",
    "crates/oso-platform/src/process/account.rs",
    "crates/oso-platform/src/process/pty.rs",
    "crates/oso-platform/src/process/pty/other.rs",
    "crates/oso-platform/src/process/pty/tests.rs",
    "crates/oso-platform/src/process/pty/unix.rs",
    "crates/oso/src/app/theme_file.rs",
    "crates/oso/src/dev/supervisor.rs",
    "crates/oso/src/emergency/copies/tests/files.rs",
    "crates/oso/src/emergency/tests/seal.rs",
    "crates/oso/src/grep/preview/tests.rs",
    "crates/oso/src/saver/tests.rs",
    "crates/oso/src/saver/tests/lists.rs",
    "crates/oso/src/walk/tests.rs",
    "crates/oso/tests/architecture/spawning.rs",
    "crates/oso/tests/e2e/harness.rs",
    "crates/oso/tests/e2e/recovery.rs",
    "docs/dev/adr/0120-the-terminal.md",
    "docs/dev/adr/0122-agent-review.md",
    "docs/dev/roadmap.md",
    "docs/dev/security.md",
    "guardrails/public-api/oso-platform-macos.txt",
    "guardrails/public-api/oso-platform.txt",
];

/// The same files in the order GitHub's "Files changed" page showed them (pull request #209).
const ON_GITHUB: [&str; 28] = [
    "crates/oso-platform/src/process/pty/other.rs",
    "crates/oso-platform/src/process/pty/tests.rs",
    "crates/oso-platform/src/process/pty/unix.rs",
    "crates/oso-platform/src/process/account.rs",
    "crates/oso-platform/src/process/pty.rs",
    "crates/oso-platform/src/lib.rs",
    "crates/oso-platform/src/process.rs",
    "crates/oso-platform/AGENTS.md",
    "crates/oso-platform/Cargo.toml",
    "crates/oso/src/app/theme_file.rs",
    "crates/oso/src/dev/supervisor.rs",
    "crates/oso/src/emergency/copies/tests/files.rs",
    "crates/oso/src/emergency/tests/seal.rs",
    "crates/oso/src/grep/preview/tests.rs",
    "crates/oso/src/saver/tests/lists.rs",
    "crates/oso/src/saver/tests.rs",
    "crates/oso/src/walk/tests.rs",
    "crates/oso/tests/architecture/spawning.rs",
    "crates/oso/tests/e2e/harness.rs",
    "crates/oso/tests/e2e/recovery.rs",
    "docs/dev/adr/0120-the-terminal.md",
    "docs/dev/adr/0122-agent-review.md",
    "docs/dev/roadmap.md",
    "docs/dev/security.md",
    "guardrails/public-api/oso-platform-macos.txt",
    "guardrails/public-api/oso-platform.txt",
    "clippy.toml",
    "Justfile",
];

#[test]
fn a_pull_request_s_files_come_as_github_lists_them() {
    const { assert!(FOLD_CASE) };
    let mut paths = BYTEWISE.to_vec();
    paths.sort_by(|a, b| path_order(a.as_bytes(), b.as_bytes()));
    assert_eq!(paths, ON_GITHUB);
    let mut reversed = ON_GITHUB.to_vec();
    reversed.reverse();
    reversed.sort_by(|a, b| path_order(a.as_bytes(), b.as_bytes()));
    assert_eq!(reversed, ON_GITHUB);
}

#[test]
fn folders_come_before_files_at_every_level() {
    let paths = ["z.rs", "a.rs", "b/z.rs", "b/a.rs", "b/c/d.rs"];
    let order = ["b/c/d.rs", "b/a.rs", "b/z.rs", "a.rs", "z.rs"];
    assert_eq!(sorted(&paths, true), order);
    assert_eq!(sorted(&paths, false), order);
    // A file and a folder of the same stem, as `review.rs` and `review/`.
    let paths = ["src/review.rs", "src/review/scope.rs"];
    assert_eq!(
        sorted(&paths, true),
        ["src/review/scope.rs", "src/review.rs"]
    );
}

#[test]
fn a_folder_s_name_compares_with_its_slash() {
    // `-` is before `/`: `oso-platform/` before `oso/`, though `oso` is a prefix.
    let paths = [
        "crates/oso/a.rs",
        "crates/oso-platform/a.rs",
        "crates/oso.d/a.rs",
    ];
    let order = [
        "crates/oso-platform/a.rs",
        "crates/oso.d/a.rs",
        "crates/oso/a.rs",
    ];
    assert_eq!(sorted(&paths, true), order);
    assert_eq!(sorted(&paths, false), order);
    // A folder named after a letter past `/` comes after it.
    assert_eq!(
        sorted(&["a_b/x", "a/x"], true),
        ["a/x", "a_b/x"],
        "`_` is past `/`"
    );
    // Files compare without one: `oso` before `oso-platform`.
    assert_eq!(
        sorted(&["oso-platform", "oso"], true),
        ["oso", "oso-platform"]
    );
}

#[test]
fn a_file_and_a_folder_of_one_name_put_the_folder_first() {
    assert_eq!(path_order(b"a", b"a/b"), Ordering::Greater);
    assert_eq!(path_order(b"a/b", b"a"), Ordering::Less);
    assert_eq!(path_order(b"x/a", b"x/a/b/c"), Ordering::Greater);
}

#[test]
fn case_folds_or_not_with_the_bytes_as_a_tie_break() {
    let paths = ["Justfile", "clippy.toml", "a.md", "A.md", "B/x", "a/x"];
    assert_eq!(
        sorted(&paths, true),
        ["a/x", "B/x", "A.md", "a.md", "clippy.toml", "Justfile"]
    );
    assert_eq!(
        sorted(&paths, false),
        ["B/x", "a/x", "A.md", "Justfile", "a.md", "clippy.toml"]
    );
}

#[test]
fn digits_and_bytes_past_ascii_compare_as_bytes() {
    let paths = ["file2", "file10", "file1"];
    assert_eq!(sorted(&paths, true), ["file1", "file10", "file2"]);
    // Only ASCII folds: `É` stays after `e`.
    assert_eq!(sorted(&["\u{c9}.md", "e.md"], true), ["e.md", "\u{c9}.md"]);
    let invalid: &[u8] = b"a\xff";
    assert_eq!(path_order(invalid, b"a\xfe"), Ordering::Greater);
    assert_eq!(path_order(b"A\xff", invalid), Ordering::Less);
    assert_eq!(path_order(invalid, invalid), Ordering::Equal);
}

/// Paths of a few short components, from letters that fold, `/` and bytes near it.
fn path() -> impl Strategy<Value = Vec<u8>> {
    let byte = prop::sample::select(vec![b'a', b'A', b'b', b'B', b'-', b'.', b'/', b'_', 0xff]);
    prop::collection::vec(byte, 0..8)
}

proptest! {
    #[test]
    fn the_order_is_total(a in path(), b in path(), c in path(), fold in any::<bool>()) {
        let ab = order(&a, &b, fold);
        prop_assert_eq!(ab, order(&b, &a, fold).reverse());
        prop_assert_eq!(ab == Ordering::Equal, a == b);
        let bc = order(&b, &c, fold);
        if ab == bc && ab != Ordering::Equal {
            prop_assert_eq!(order(&a, &c, fold), ab);
        }
        if ab != Ordering::Greater && bc != Ordering::Greater {
            prop_assert_ne!(order(&a, &c, fold), Ordering::Greater);
        }
    }
}
