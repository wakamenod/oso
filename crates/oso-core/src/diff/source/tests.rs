//! Tests of where a diff's line comes from: the side, the line and column, and the path.
//!
//! Must not depend on: `buffer`, `editor` or the disk; these read ropes.

use super::{Side, Source, source_at};
use crate::rope::Rope;

const PATCH: &str = "\
Subject: [PATCH] Fix it
---
diff --git a/src/a.rs b/src/a.rs
index 1234567..89abcde 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -10,3 +20,4 @@ fn main() {
 one
-two
+deux
+trois
 four
--
2.47.0
";

fn at(text: &str, row: usize, column: usize, other: bool) -> Result<Source, String> {
    source_at(&Rope::from(text), row, column, other)
}

fn source(path: &str, side: Side, line: u64, column: usize) -> Result<Source, String> {
    Ok(Source {
        path: path.to_owned(),
        side,
        line,
        column,
    })
}

#[test]
fn a_hunk_s_lines_go_to_their_side_s_line() {
    // ` one` is line 10 old and 20 new; the column loses the line's first character.
    assert_eq!(
        at(PATCH, 7, 3, false),
        source("b/src/a.rs", Side::New, 20, 2)
    );
    // `-two` is the old side's line 11.
    assert_eq!(
        at(PATCH, 8, 0, false),
        source("a/src/a.rs", Side::Old, 11, 0)
    );
    // `+trois` is the new side's line 22, and on the old side it comes before line 12.
    assert_eq!(
        at(PATCH, 10, 1, false),
        source("b/src/a.rs", Side::New, 22, 0)
    );
    assert_eq!(
        at(PATCH, 10, 1, true),
        source("a/src/a.rs", Side::Old, 12, 0)
    );
    // A removed line's other side is the new one.
    assert_eq!(
        at(PATCH, 8, 0, true),
        source("b/src/a.rs", Side::New, 21, 0)
    );
    // The hunk's header is its first line, at column 0.
    assert_eq!(
        at(PATCH, 6, 9, false),
        source("b/src/a.rs", Side::New, 20, 0)
    );
}

#[test]
fn a_file_s_header_goes_to_its_first_hunk_s_line() {
    for row in 2..=5 {
        assert_eq!(
            at(PATCH, row, 4, false),
            source("b/src/a.rs", Side::New, 20, 0),
            "{row}"
        );
    }
    assert_eq!(
        at(PATCH, 3, 4, true),
        source("a/src/a.rs", Side::Old, 10, 0)
    );
}

#[test]
fn lines_outside_any_hunk_go_nowhere() {
    // The subject, and the signature past the hunk's counts.
    for row in [0, 12, 13] {
        assert!(at(PATCH, row, 0, false).is_err(), "{row}");
    }
}

#[test]
fn dev_null_gives_the_other_side_and_renames_name_their_files() {
    let new = "--- /dev/null\n+++ b/new.txt\n@@ -0,0 +1,2 @@\n+a\n+b\n";
    assert_eq!(at(new, 4, 0, true), source("b/new.txt", Side::New, 2, 0));
    let gone = "--- a/old.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-a\n";
    assert_eq!(at(gone, 3, 0, false), source("a/old.txt", Side::Old, 1, 0));
    let moved = "diff --git a/x b/y\nsimilarity index 100%\nrename from x\nrename to y\n";
    assert_eq!(at(moved, 0, 0, false), source("y", Side::New, 1, 0));
    assert_eq!(at(moved, 2, 0, true), source("x", Side::Old, 1, 0));
    let mode = "diff --git a/run.sh b/run.sh\nold mode 100644\nnew mode 100755\n";
    assert_eq!(at(mode, 1, 0, false), source("b/run.sh", Side::New, 1, 0));
}

#[test]
fn a_plain_diff_s_paths_and_hunks_without_counts() {
    let plain = "--- a.c\t2026-12-21\n+++ /abs/b.c\t2026-12-21\n@@ -3 +3 @@\n-x\n+y\n";
    assert_eq!(at(plain, 4, 0, false), source("/abs/b.c", Side::New, 3, 0));
    assert_eq!(at(plain, 3, 0, false), source("a.c", Side::Old, 3, 0));
}

#[test]
fn a_header_s_long_path_is_read_whole_and_a_long_hunk_is_walked() {
    let long = format!("src/{}/a.rs", "deep/".repeat(30));
    let lines = " x\n".repeat(5_000);
    let text = format!("--- a/{long}\n+++ b/{long}\n@@ -1,5001 +1,5001 @@\n{lines} y\n");
    assert_eq!(
        at(&text, 5_003, 0, false),
        source(&format!("b/{long}"), Side::New, 5_001, 0)
    );
}
