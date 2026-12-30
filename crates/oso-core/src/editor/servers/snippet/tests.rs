//! Tests of filling in a snippet (ADR 0379): the selection at each stop, what ends it, an edit
//! elsewhere, another window, a reload and undo.
//!
//! Must not depend on: the host or its servers; these drive the editor alone.

use crate::buffer::{Buffer, Replacement};
use crate::editor::Editor;
use crate::frame::{CellRect, FrameSize, Way};
use crate::selection::{MarkActive, SelectionSet};
use crate::window::Screen;

/// An editor whose text is `// x` and a line with `add(aa, bb)` in it, being filled in.
fn filling() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", "// x\n  add(aa, bb);\n"));
    editor.current_mut().0.selections = SelectionSet::new(18);
    editor.start_snippet(7..18, &[4..6, 8..10, 11..11]);
    editor
}

fn selected(editor: &Editor) -> Option<String> {
    let selections = &editor.window().selections;
    (selections.mark_active().is_active()).then(|| {
        let range = selections.primary().range();
        editor.current().1.text().to_string()[range].to_owned()
    })
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

fn put(editor: &mut Editor, range: std::ops::Range<usize>, text: &str) {
    let id = editor.window().buffer();
    editor
        .apply_edits(id, &[Replacement { range, text }])
        .unwrap();
}

fn move_to(editor: &mut Editor, at: usize) {
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_snippet();
}

#[test]
fn each_stop_is_selected_in_turn_and_the_end_has_the_cursor_alone() {
    let mut editor = filling();
    assert_eq!(selected(&editor).as_deref(), Some("aa"));
    assert_eq!(cursor(&editor), 13, "at its end");
    assert!(editor.snippet_next());
    assert_eq!(selected(&editor).as_deref(), Some("bb"));
    assert!(editor.snippet_previous());
    assert_eq!(selected(&editor).as_deref(), Some("aa"));
    assert!(editor.snippet_next() && editor.snippet_next());
    assert_eq!((selected(&editor), cursor(&editor)), (None, 18));
    assert!(!editor.snippet_filling());
    assert!(!editor.snippet_next() && !editor.snippet_previous() && !editor.snippet_quit());
}

#[test]
fn an_end_inside_the_text_takes_the_cursor_and_leaves_nothing_to_fill_in() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.py", "f()"));
    editor.current_mut().0.selections = SelectionSet::new(3);
    editor.start_snippet(0..3, std::slice::from_ref(&(2..2)));
    assert_eq!(cursor(&editor), 2);
    assert!(!editor.snippet_filling());
}

#[test]
fn quitting_keeps_the_text_and_the_cursor() {
    let mut editor = filling();
    assert!(editor.snippet_quit());
    assert_eq!((selected(&editor), cursor(&editor)), (None, 13));
    assert!(!editor.snippet_filling());
}

#[test]
fn it_ends_once_the_cursor_is_out_of_its_text() {
    let mut editor = filling();
    // In the name, and before the closer.
    for inside in [7, 9, 17] {
        move_to(&mut editor, inside);
        assert!(editor.snippet_filling(), "{inside}");
    }
    editor.snippet_next();
    assert_eq!(selected(&editor).as_deref(), Some("bb"), "it goes on");
    for outside in [6, 18, 0] {
        let mut editor = filling();
        move_to(&mut editor, outside);
        move_to(&mut editor, 13);
        assert!(!editor.snippet_filling(), "{outside}: over for good");
    }
}

#[test]
fn an_edit_elsewhere_keeps_the_stop_selected() {
    let mut editor = filling();
    put(&mut editor, 0..0, "#include <a>\n");
    assert_eq!(selected(&editor).as_deref(), Some("aa"));
    editor.snippet_next();
    assert_eq!(selected(&editor).as_deref(), Some("bb"));
    // A region the person made or moved is not brought back.
    let mut editor = filling();
    editor
        .current_mut()
        .0
        .selections
        .set_mark_active(MarkActive::Inactive);
    editor.follow_snippet();
    put(&mut editor, 0..0, "// y\n");
    assert_eq!(selected(&editor), None);
}

#[test]
fn it_waits_while_another_window_is_in_front() {
    let mut editor = filling();
    let first = editor.window().id();
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.split_window(Way::Down, false).unwrap();
    editor.other_window(1);
    assert_ne!(editor.window().id(), first);
    editor.follow_snippet();
    assert!(!editor.snippet_filling(), "its keys are off");
    editor.other_window(1);
    editor.follow_snippet();
    assert!(editor.snippet_filling(), "and on again");
}

#[test]
fn another_takes_its_place() {
    let mut editor = filling();
    editor.start_snippet(0..4, &[3..4, 4..4]);
    assert_eq!(selected(&editor).as_deref(), Some("x"));
    assert!(editor.snippet_next());
    assert_eq!(cursor(&editor), 4);
    assert!(!editor.snippet_filling());
}

/// The cells of the stops not yet reached, in the selected window.
fn framed(editor: &Editor) -> Vec<CellRect> {
    let id = editor.window().id();
    let (mut screen, mut out) = (Screen::default(), Vec::new());
    editor.screen_of(id, &mut screen);
    let area = editor.window_in_tree(id).unwrap().2.text;
    editor.snippet_cells(id, &screen, &mut out);
    (out.iter())
        .map(|cells| CellRect {
            row: cells.row - area.row,
            column: cells.column - area.column,
            ..*cells
        })
        .collect()
}

#[test]
fn the_stops_not_yet_reached_have_cells_and_the_others_none() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.c", "// x\n  add(aa, 日, );\n"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(22);
    // `add(aa, 日, )`, with an empty stop before the closer.
    editor.start_snippet(7..21, &[4..6, 8..11, 13..13, 14..14]);
    let cells = |column, columns| CellRect {
        row: 1,
        column,
        rows: 1,
        columns,
    };
    assert_eq!(framed(&editor), [cells(10, 2), cells(14, 0)]);
    // Each moves with what is typed before it.
    put(&mut editor, 11..13, "1");
    assert_eq!(framed(&editor), [cells(9, 2), cells(13, 0)]);
    editor.snippet_next();
    assert_eq!(framed(&editor), [cells(13, 0)]);
    editor.snippet_quit();
    assert!(framed(&editor).is_empty());
}

#[test]
fn only_the_snippet_s_own_window_frames_them() {
    let mut editor = filling();
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    assert_eq!(framed(&editor).len(), 1);
    let first = editor.window().id();
    editor.split_window(Way::Down, false).unwrap();
    editor.other_window(1);
    assert_ne!(editor.window().id(), first);
    assert!(framed(&editor).is_empty(), "the same buffer beside it");
    editor.other_window(1);
    assert_eq!(framed(&editor).len(), 1);
}

#[test]
fn its_debug_says_nothing_of_its_text() {
    let editor = filling();
    let said = format!("{:?}", editor.servers.filling.as_ref().unwrap());
    assert_eq!(said, "Filling { .. }");
}
