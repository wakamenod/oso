//! Tests of a diff's line reader: each line's kind as a hunk's counts say, a hunk's header,
//! a header's path, the first lines' test, and how much of a line is read.
//!
//! Must not depend on: `buffer` or `editor`; these read ropes.

use super::{Hunk, Kind, Side, header_path, hunk_header, lines, looks_like_diff};
use crate::rope::Rope;

fn kinds(text: &str) -> Vec<Kind> {
    lines(&Rope::from(text)).map(|(_, kind)| kind).collect()
}

#[test]
fn a_git_diff_s_lines_are_told_apart() {
    use Kind::{Added, Context, FileHeader, HunkHeader, NoNewline, Plain, Removed};
    let text = "\
diff --git a/src/a.rs b/src/a.rs
index 1234567..89abcde 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@ fn main() {
 one
-two
+deux
 three
\\ No newline at end of file
";
    assert_eq!(
        kinds(text),
        [
            FileHeader, FileHeader, FileHeader, FileHeader, HunkHeader, Context, Removed, Added,
            Context, NoNewline, Plain
        ]
    );
}

#[test]
fn a_hunk_s_counts_say_where_it_ends() {
    use Kind::{Added, Context, FileHeader, HunkHeader, Plain, Removed};
    // A removed `-- x` and an added `++ y` are not a file's header inside a hunk, and the
    // commit message's `- item` before it and the text after it are plain.
    let text = "\
Subject: [PATCH] Fix it

- item
---
--- a.lua
+++ a.lua
@@ -1,2 +1,2 @@
--- x
+++ y
 kept
--
2.47.0
";
    assert_eq!(
        kinds(text),
        [
            Plain, Plain, Plain, Plain, FileHeader, FileHeader, HunkHeader, Removed, Added,
            Context, Plain, Plain, Plain
        ]
    );
}

#[test]
fn an_empty_line_in_a_hunk_is_context_and_a_short_hunk_ends_at_a_header() {
    use Kind::{Context, FileHeader, HunkHeader, Plain};
    let text = "@@ -1,3 +1,3 @@\n a\n\ndiff --git a/b b/b\nnot a hunk\n";
    assert_eq!(
        kinds(text),
        [HunkHeader, Context, Context, FileHeader, Plain, Plain]
    );
}

#[test]
fn hunk_headers_give_both_sides() {
    assert_eq!(
        hunk_header("@@ -40,3 +41,7 @@ impl A {"),
        Some(Hunk {
            old: (40, 3),
            new: (41, 7)
        })
    );
    assert_eq!(
        hunk_header("@@ -1 +0,0 @@"),
        Some(Hunk {
            old: (1, 1),
            new: (0, 0)
        })
    );
    for not in [
        "@@ -a +1 @@",
        "@@ -1 +1",
        "@@@ -1 -1 +1 @@@",
        " @@ -1 +1 @@",
        "@@ -1, +1 @@",
    ] {
        assert_eq!(hunk_header(not), None, "{not}");
    }
}

#[test]
fn header_paths_lose_times_and_git_s_quotes() {
    assert_eq!(
        header_path("--- a/src/a.rs"),
        Some((Side::Old, "a/src/a.rs".to_owned()))
    );
    assert_eq!(
        header_path("+++ new/a.c\t2026-12-21 10:00:00.000000000 +0900"),
        Some((Side::New, "new/a.c".to_owned()))
    );
    assert_eq!(
        header_path("+++ \"b/caf\\303\\251 \\\"x\\\".txt\""),
        Some((Side::New, "b/café \"x\".txt".to_owned()))
    );
    assert_eq!(header_path("--- /dev/null"), None);
    assert_eq!(header_path("+++ \"b/\\377\""), None);
    assert_eq!(header_path("+++ \"b/open"), None);
    assert_eq!(header_path("@@ -1 +1 @@"), None);
}

#[test]
fn a_diff_is_known_by_its_first_lines() {
    assert!(looks_like_diff("diff --git a/x b/x", "index 1..2"));
    assert!(looks_like_diff(
        "From 0123456789abcdef0123456789abcdef01234567 Mon Sep 17 00:00:00 2001",
        "From: A <a@example.com>"
    ));
    assert!(looks_like_diff(
        "--- a.c\t2026-12-21",
        "+++ b.c\t2026-12-21"
    ));
    assert!(!looks_like_diff("From here on", "nothing"));
    assert!(!looks_like_diff("--- ", "a heading"));
    assert!(!looks_like_diff("# Notes", "diff --git a/x b/x"));
}

#[test]
fn only_a_line_s_head_is_read() {
    let long = format!("+{}\n", "é".repeat(super::HEAD));
    let text = format!("@@ -0,0 +1 @@\n{long}");
    assert_eq!(kinds(&text)[..2], [Kind::HunkHeader, Kind::Added]);
}
