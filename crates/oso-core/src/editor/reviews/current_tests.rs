//! A review's current hunk on the editor (ADR 0201): its first as the review opens, the one the
//! cursor was in last, kept between hunks and found again in a new text, and what the modeline
//! says of it.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files.

use crate::editor::reviews::panes::tests::{editor_with_review, go, lines, rows, text_of};
use crate::editor::{Editor, ReviewId};
use crate::review::{RowKind, Side};

/// The review's modeline, after its mode.
fn modeline(editor: &Editor) -> String {
    let mut status = crate::editor::Status::default();
    editor.status_into(editor.window().id(), &mut status);
    status.state
}

/// Puts in a text of three one-line hunks: rows 1 to 3, 4 to 6 and 7 and 8.
fn three_hunks(editor: &mut Editor, id: ReviewId) {
    let text = "modified  a.rs\n@@ -1 +1 @@\n-a\n+A\n@@ -5 +5 @@\n-e\n+E\n@@ -8,0 +9 @@\n+i\n";
    let rows = rows(&[
        (RowKind::File, 1),
        (RowKind::Hunk { hunk: 0 }, 1),
        (lines(0, Side::Old, 1), 1),
        (lines(0, Side::New, 1), 1),
        (RowKind::Hunk { hunk: 1 }, 1),
        (lines(1, Side::Old, 5), 1),
        (lines(1, Side::New, 5), 1),
        (RowKind::Hunk { hunk: 2 }, 1),
        (lines(2, Side::New, 9), 1),
    ]);
    let (text, rows, highlights) = text_of(text, rows);
    let _ = editor.set_review_text(id, text, rows, highlights, &|_, _, number| Some(number));
}

#[test]
fn the_first_hunk_is_current_as_the_review_opens_and_the_cursors_after() {
    let (mut editor, id, _) = editor_with_review(100);
    three_hunks(&mut editor, id);
    assert!(
        modeline(&editor).ends_with("diff 1 of 3"),
        "{}",
        modeline(&editor)
    );
    go(&mut editor, 5);
    assert!(modeline(&editor).ends_with("diff 2 of 3"));
    // On the file's header, between hunks: the hunk stays current.
    go(&mut editor, 0);
    assert!(modeline(&editor).ends_with("diff 2 of 3"));
    go(&mut editor, 8);
    assert!(modeline(&editor).ends_with("diff 3 of 3"));
}

#[test]
fn a_new_text_that_puts_a_hunk_above_keeps_the_current_one_by_its_first_line() {
    let (mut editor, id, _) = editor_with_review(100);
    three_hunks(&mut editor, id);
    go(&mut editor, 5);
    go(&mut editor, 0);
    assert!(modeline(&editor).ends_with("diff 2 of 3"));
    // A hunk comes above them all: the one the person was on is the third now.
    let text = "modified  a.rs\n@@ -0,0 +1 @@\n+z\n@@ -1 +2 @@\n-a\n+A\n@@ -5 +6 @@\n-e\n+E\n@@ -8,0 +10 @@\n+i\n";
    let rows = rows(&[
        (RowKind::File, 1),
        (RowKind::Hunk { hunk: 0 }, 1),
        (lines(0, Side::New, 1), 1),
        (RowKind::Hunk { hunk: 1 }, 1),
        (lines(1, Side::Old, 1), 1),
        (lines(1, Side::New, 2), 1),
        (RowKind::Hunk { hunk: 2 }, 1),
        (lines(2, Side::Old, 5), 1),
        (lines(2, Side::New, 6), 1),
        (RowKind::Hunk { hunk: 3 }, 1),
        (lines(3, Side::New, 10), 1),
    ]);
    let (text, rows, highlights) = text_of(text, rows);
    let _ = editor.set_review_text(id, text, rows, highlights, &|_, _, number| Some(number));
    assert!(
        modeline(&editor).ends_with("diff 3 of 4"),
        "{}",
        modeline(&editor)
    );
}

#[test]
fn the_current_hunk_takes_its_own_bands_in_the_panes_and_none_in_the_stream() {
    use crate::editor::reviews::panes::tests::switch;
    use crate::frame::Way;
    let (mut editor, id, window) = editor_with_review(200);
    let cells = |editor: &Editor, window| {
        let mut screen = crate::window::Screen::default();
        editor.screen_of(window, &mut screen);
        let mut cells = crate::editor::ReviewCells::default();
        editor.review_cells(window, &screen, &mut cells);
        cells
    };
    // The stream keeps its colours (ADR 0201, Q4).
    let stream = cells(&editor, window);
    assert!(stream.current_added.is_empty() && stream.current_removed.is_empty());
    assert!(!stream.removed.is_empty());
    switch(&mut editor, id, window, Way::Across).unwrap();
    let other = editor.pair_of(window).unwrap();
    for pane in [window, other] {
        let pane = cells(&editor, pane);
        // The only hunk is the current one: all its lines take the stronger bands.
        assert!(pane.removed.is_empty() && pane.added.is_empty(), "{pane:?}");
        assert!(!pane.current_removed.is_empty() || !pane.current_added.is_empty());
    }
}
