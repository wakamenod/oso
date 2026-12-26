//! Tests of the keys that add cursors in a buffer with fields (ADR 0134, "Editing names"):
//! each cursor is where typing goes in.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::Toward;
use crate::buffer::{Buffer, Fields, Replacement};
use crate::editor::Editor;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::ViewSize;

/// Lines with a field from column 5 to their end, with a line with none between them.
const TEXT: &str = "old head\n old old one\n old old two\nold head\n old old end\n";

fn editor() -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", TEXT));
    editor.set_view_size(ViewSize::new(10, 80));
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    let lines = [(1, 7, None), (2, 7, None), (4, 7, None)];
    let fields = Fields::new(buffer.text(), 5, lines);
    buffer.set_fields(Some(fields));
    editor
}

fn select(editor: &mut Editor, mark: usize, cursor: usize) {
    let selection = Selection {
        cursor,
        mark: Some(mark),
        goal: None,
    };
    let mut set = SelectionSet::from_parts(vec![selection], 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    let selected = editor.selected;
    editor.windows[selected].selections = set;
}

/// Types `text` over each cursor's region.
fn typed(editor: &mut Editor, text: &str) -> String {
    let ranges: Vec<_> = editor
        .window()
        .selections
        .iter()
        .map(Selection::range)
        .collect();
    let edits: Vec<_> = (ranges.into_iter())
        .map(|range| Replacement { range, text })
        .collect();
    let id = editor.window().buffer();
    editor
        .apply_edits(id, &edits)
        .expect("every cursor is in a field");
    editor.current().1.text().to_string()
}

#[test]
fn a_cursor_goes_on_each_line_with_a_field_alone() {
    let mut editor = editor();
    let start = TEXT.find("old one").unwrap();
    let end = TEXT.find("old end").unwrap();
    select(&mut editor, start, end);
    editor.edit_lines().unwrap();
    let set = &editor.window().selections;
    assert_eq!((set.len(), set.primary().cursor), (3, end));
    assert!(set.iter().all(|one| one.mark.is_none()));
    assert_eq!(
        typed(&mut editor, "x"),
        "old head\n old xold one\n old xold two\nold head\n old xold end\n"
    );
}

#[test]
fn from_a_line_with_no_field_the_nearest_line_s_cursor_is_the_primary() {
    let two = TEXT.find("old two").unwrap();
    for (mark, cursor, primary) in [
        (two, 0, TEXT.find("old one").unwrap()),
        (two, TEXT.rfind("old head").unwrap(), two),
    ] {
        let mut editor = editor();
        select(&mut editor, mark, cursor);
        editor.edit_lines().unwrap();
        assert_eq!(editor.window().selections.primary().cursor, primary);
    }
}

#[test]
fn lines_with_no_field_among_them_get_cursors_as_elsewhere() {
    let mut editor = editor();
    select(&mut editor, 0, 3);
    editor.edit_lines().unwrap();
    assert_eq!(editor.window().selections.primary().cursor, 3);
}

#[test]
fn every_occurrence_is_every_one_in_a_field() {
    let mut editor = editor();
    let start = TEXT.find("old one").unwrap();
    select(&mut editor, start, start + 3);
    editor.mark_all_like_this().unwrap();
    assert_eq!(editor.window().selections.len(), 3);
    assert_eq!(
        typed(&mut editor, "new"),
        "old head\n old new one\n old new two\nold head\n old new end\n"
    );
}

#[test]
fn every_occurrence_from_outside_leaves_no_cursor_there() {
    let mut editor = editor();
    select(&mut editor, 0, 3);
    editor.mark_all_like_this().unwrap();
    assert_eq!(
        typed(&mut editor, "new"),
        "old head\n old new one\n old new two\nold head\n old new end\n"
    );
}

#[test]
fn the_next_and_the_previous_occurrence_pass_what_is_outside() {
    for (word, toward) in [("old one", Toward::Next), ("old end", Toward::Previous)] {
        let mut editor = editor();
        let start = TEXT.find(word).unwrap();
        select(&mut editor, start, start + 3);
        editor.mark_like_this(toward, 2).unwrap();
        assert_eq!(
            typed(&mut editor, "new"),
            "old head\n old new one\n old new two\nold head\n old new end\n"
        );
    }
}
