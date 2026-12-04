//! A review's two panes of whole files (ADR 0201): a switch from the unified text on a hunk's
//! header, which those panes do not show, goes to the hunk's first row.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files.

use crate::editor::{Editor, ReviewId};
use crate::frame::{FrameSize, Way};
use crate::project::ProjectId;
use crate::review::{RowKind, Side};
use crate::window::WindowId;

use super::tests::{at, go, lines, rows, text_of};

fn context(line: u32) -> RowKind {
    RowKind::Context {
        old: line,
        new: line,
    }
}

/// An editor showing a review of two hunks between unchanged lines unified, `-two` into
/// `+two` and `-four` removed.
fn editor_with_two_hunks() -> (Editor, ReviewId, WindowId) {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 200,
    });
    let (id, buffer) = editor.add_review(ProjectId(0), "*review: uncommitted p*".into());
    editor.show(buffer);
    let text = "modified  a.rs\n one\n@@ -2 +2 @@\n-two\n+two\n three\n@@ -4 +3,0 @@\n-four\n";
    let unified = rows(&[
        (RowKind::File, 1),
        (context(1), 1),
        (RowKind::Hunk { hunk: 0 }, 1),
        (lines(0, Side::Old, 2), 1),
        (lines(0, Side::New, 2), 1),
        (context(3), 1),
        (RowKind::Hunk { hunk: 1 }, 1),
        (lines(1, Side::Old, 4), 1),
    ]);
    let (text, unified, highlights) = text_of(text, unified);
    let _ = editor.set_review_text(id, text, unified, highlights, &|_, _, number| Some(number));
    let window = editor.window().id();
    (editor, id, window)
}

/// Puts in that review's panes of whole files and shows them in `window`: no hunk header in
/// them, and a filler row beside `-four` in the new pane (ADR 0201).
fn switch_to_whole_files(editor: &mut Editor, id: ReviewId, window: WindowId) {
    let old = "modified  a.rs\n one\n-two\n three\n-four\n";
    let new = "modified  a.rs\n one\n+two\n three\n\n";
    let old_rows = rows(&[
        (RowKind::File, 1),
        (context(1), 1),
        (lines(0, Side::Old, 2), 1),
        (context(3), 1),
        (lines(1, Side::Old, 4), 1),
    ]);
    let new_rows = rows(&[
        (RowKind::File, 1),
        (context(1), 1),
        (lines(0, Side::New, 2), 1),
        (context(3), 1),
        (RowKind::Filler, 1),
    ]);
    let _ = editor.set_review_panes(
        id,
        text_of(old, old_rows),
        text_of(new, new_rows),
        &|_, _, number| Some(number),
    );
    editor.show_review_panes(window, Way::Across).unwrap();
}

#[test]
fn a_hunks_header_goes_to_its_first_row_in_whole_files_panes() {
    // On the first hunk's header, where `n` leaves the cursor unified: its `+two`, selected,
    // not the file's header.
    let (mut editor, id, window) = editor_with_two_hunks();
    go(&mut editor, 2);
    switch_to_whole_files(&mut editor, id, window);
    let (_, new) = editor.review_panes(id).unwrap();
    let other = editor.pair_of(window).unwrap();
    assert_eq!(at(&editor, other), (2, new));
    assert_eq!(editor.window().id(), other);
    // On the header of the hunk that only removes: its `-four`, in the old pane, as the new
    // one has only a filler row there.
    let (mut editor, id, window) = editor_with_two_hunks();
    go(&mut editor, 6);
    switch_to_whole_files(&mut editor, id, window);
    let (old, _) = editor.review_panes(id).unwrap();
    assert_eq!(at(&editor, window), (4, old));
    assert_eq!(editor.window().id(), window);
}
