//! Tests of query-replace in a buffer with fields (ADR 0134, "Editing names"): it looks only
//! in them.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::ReplaceAnswer::{self, All, Replace};
use crate::buffer::{Buffer, Fields};
use crate::editor::{Editor, Status};
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::ViewSize;

/// Two lines with a field from column 5 to their end, between lines with none.
const TEXT: &str = "old head\n old old one old\n old old two\nold end\n";

fn editor() -> Editor {
    with_fields(TEXT, 5, &[(1, 11, None), (2, 7, None)])
}

fn with_fields(text: &str, column: usize, fields: &[(usize, usize, Option<usize>)]) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_view_size(ViewSize::new(10, 80));
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    let fields = Fields::new(buffer.text(), column, fields.iter().copied());
    buffer.set_fields(Some(fields));
    editor
}

fn begin(editor: &mut Editor, from: &str, to: &str, regexp: bool) {
    editor.begin_undo_group();
    editor.replace_begin(from, to, regexp).unwrap();
    editor.end_undo_group();
}

fn answer(editor: &mut Editor, answer: ReplaceAnswer) {
    editor.begin_undo_group();
    editor.replace_answer(answer);
    while editor.replace_works() {
        editor.replace_continue();
    }
    editor.end_undo_group();
}

fn text(editor: &Editor) -> String {
    editor.current().1.text().to_string()
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.window().id(), &mut status);
    status.echo.clone()
}

#[test]
fn all_replaces_in_the_fields_and_passes_what_is_outside() {
    let mut editor = editor();
    begin(&mut editor, "old", "new", false);
    answer(&mut editor, All);
    assert_eq!(
        text(&editor),
        "old head\n old new one new\n old new two\nold end\n"
    );
    assert!(echo(&editor).contains("Replaced 3 occurrences"));
    editor.undo().unwrap();
    assert_eq!(text(&editor), TEXT);
}

#[test]
fn each_answer_goes_from_field_to_field() {
    let mut editor = editor();
    begin(&mut editor, "old", "o", false);
    for _ in 0..3 {
        answer(&mut editor, Replace);
    }
    assert_eq!(
        text(&editor),
        "old head\n old o one o\n old o two\nold end\n"
    );
    assert!(editor.replace().is_none());
}

#[test]
fn a_region_leaves_only_its_part_of_the_fields() {
    let mut editor = editor();
    let end = TEXT.find("one").unwrap();
    let selection = Selection {
        cursor: end,
        mark: Some(0),
        goal: None,
    };
    let mut set = SelectionSet::from_parts(vec![selection], 0).unwrap();
    set.set_mark_active(MarkActive::Active);
    let selected = editor.selected;
    editor.windows[selected].selections = set;
    begin(&mut editor, "old", "new", false);
    answer(&mut editor, All);
    assert_eq!(
        text(&editor),
        "old head\n old new one old\n old old two\nold end\n"
    );
}

#[test]
fn a_regexp_matches_in_the_fields_alone() {
    let mut editor = editor();
    begin(&mut editor, r"o\w+", "x", true);
    answer(&mut editor, All);
    assert_eq!(text(&editor), "old head\n old x x x\n old x two\nold end\n");
}

#[test]
fn a_replacement_no_field_takes_ends_the_session_and_says_so() {
    for first in [Replace, All] {
        let mut editor = editor();
        begin(&mut editor, "old", "a\nb", false);
        answer(&mut editor, first);
        assert_eq!(text(&editor), TEXT);
        assert!(editor.replace().is_none());
        assert!(
            echo(&editor).contains("Text is read-only"),
            "{}",
            echo(&editor)
        );
    }
}
