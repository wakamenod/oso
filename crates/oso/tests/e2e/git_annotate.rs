//! A file's annotation in a running instance (ADR 0209): `C-x v g` shows each line of the
//! buffer's text after its commit's columns, with its unsaved and uncommitted lines saying so;
//! `v` hides and shows the columns; `RET` goes to the line in the file; an edit of the file
//! marks the annotation stale, and the person's save reads it again while it is shown.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The reading, the
//! text and the keys have their own tests.

use super::cursor;
use super::git_status::{project, rows_until, trusted_status};
use super::harness::Scratch;

/// Whether `row` starts with a commit's first 8 hex digits.
fn committed(row: &str) -> bool {
    row.get(..8)
        .is_some_and(|id| id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_annotation_shows_each_lines_commit_goes_to_a_line_and_reads_again_after_a_save() {
    let scratch = Scratch::new("git-annotate");
    let file = project(&scratch);
    let mut app = trusted_status(&scratch, &file);
    // Back in `a.txt`, line 5 edited and not saved.
    app.send_keys("q");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    app.send_keys("M-< C-n C-n C-n C-n x");
    app.send_keys("C-x v g");
    app.wait_for("the annotation", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
    });
    let shown = rows_until(&mut app, |rows| rows.len() >= 15);
    assert!(
        committed(&shown[0]) && shown[0].ends_with(" │ 1"),
        "{shown:?}"
    );
    assert!(shown[0].contains(" e2e "), "{shown:?}");
    // Line 2 changed on disk, line 5 in the buffer: neither is committed.
    assert!(
        shown[1].starts_with("uncommitted ") && shown[1].ends_with(" │ two"),
        "{shown:?}"
    );
    assert!(
        shown[4].starts_with("uncommitted ") && shown[4].ends_with(" │ x5"),
        "{shown:?}"
    );
    // Point is on the line it was on in the file.
    assert_eq!(cursor(&app.state()).0, 4);
    // `v` hides the columns and shows them again.
    app.send_keys("v");
    let hidden = rows_until(&mut app, |rows| rows.first().is_some_and(|row| row == "1"));
    assert_eq!(&hidden[..5], ["1", "two", "3", "4", "x5"]);
    app.send_keys("v");
    rows_until(&mut app, |rows| {
        rows.first().is_some_and(|row| committed(row))
    });
    // Two windows: the annotation beside the file, at its line 5.
    app.send_keys("C-x 2 RET");
    app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    assert_eq!(cursor(&app.state()).0, 4);
    // An edit marks the annotation stale; the person's save reads it again.
    app.send_keys("y");
    app.send_keys("C-x o");
    app.wait_for("the stale mark", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| modeline.contains("stale: g reads it again"))
    });
    app.send_keys("C-x o C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    app.send_keys("C-x o");
    app.wait_for("the annotation read again", |state| {
        state["buffer"]["name"] == "*annotate: a.txt*"
            && state["modeline"]
                .as_str()
                .is_some_and(|modeline| !modeline.contains("stale"))
    });
    let shown = rows_until(&mut app, |rows| {
        rows.get(4).is_some_and(|row| row.ends_with(" │ yx5"))
    });
    assert!(shown[4].starts_with("uncommitted "), "{shown:?}");
}
