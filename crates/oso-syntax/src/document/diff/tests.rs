//! Tests of a diff's highlighting (ADR 0334): each kind of line in its face, a whole line, and an
//! edit of a hunk's header that changes lines far below it.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    Comment, DiffAdded, DiffFileHeader, DiffHunkHeader, DiffRemoved,
};
use oso_core::syntax::Splice;

use super::super::highlight_tests::{assert_plain, assert_runs, highlighted, runs};
use super::super::tests::{LONG, apply};
use super::super::{Document, Highlighted, wall};
use crate::language::Language;
use crate::queries::Queries;

const GIT: &str = "\
Subject: [PATCH] Fix it

- item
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

#[test]
fn each_line_takes_its_kind_s_face_whole() {
    let runs = runs(&highlighted(Language::Diff, GIT));
    assert_runs(
        &runs,
        &[
            ("diff --git a/src/a.rs b/src/a.rs", DiffFileHeader),
            ("index 1234567..89abcde 100644", DiffFileHeader),
            ("--- a/src/a.rs", DiffFileHeader),
            ("+++ b/src/a.rs", DiffFileHeader),
            ("@@ -1,3 +1,3 @@ fn main() {", DiffHunkHeader),
            ("-two", DiffRemoved),
            ("+deux", DiffAdded),
            ("\\ No newline at end of file", Comment),
        ],
    );
    // The commit message's `- item` is before any hunk, and context keeps the text's colour.
    assert_plain(&runs, "- item");
    assert_plain(&runs, "Subject");
    assert_plain(&runs, " one");
}

#[test]
fn an_edit_of_a_hunk_s_counts_colours_the_lines_it_takes_in() {
    let text = "@@ -1,1 +1,1 @@\n-a\n+b\n-c\n+d\n";
    let mut document = Document::with_long_lines(Language::Diff, Rope::from(text));
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
    assert_plain(&runs(&document), "-c");
    // `1,1` becomes `1,2` on both sides: `-c` and `+d` are the hunk's now.
    let at = text.find("1,1 +").unwrap();
    let batch = [
        (
            Splice {
                start: at + 2,
                old_len: 1,
                new_len: 1,
            },
            "2".to_owned(),
        ),
        (
            Splice {
                start: at + 7,
                old_len: 1,
                new_len: 1,
            },
            "2".to_owned(),
        ),
    ];
    let after = apply(&Rope::from(text), &batch);
    assert_eq!(after.to_string(), "@@ -1,2 +1,2 @@\n-a\n+b\n-c\n+d\n");
    let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
    document.edit(&splices, &after);
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
    assert_runs(&runs(&document), &[("-c", DiffRemoved), ("+d", DiffAdded)]);
}
