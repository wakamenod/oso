//! Tests of `C-c C-c` in Markdown (ADR 0286, PR 2): the table at each cursor aligned once, the
//! cursors kept in their cells, fenced code left alone, CRLF rows, one undo step, and what it
//! refuses.
//!
//! Must not depend on: `command` or `keymap`; the dispatcher's calls are written out here.

use super::TableError;
use crate::buffer::{Buffer, BufferId, EditError, Mode};
use crate::editor::Editor;
use crate::editor::edit_tests::{cursors, set_at, text};

/// An editor showing `marked` in `mode`, with cursors at the `@` marks, which are taken out.
fn editor_in(mode: Mode, marked: &str) -> (Editor, BufferId) {
    let text = marked.replace('@', "");
    let mut at = Vec::new();
    for (index, _) in marked.match_indices('@') {
        at.push(index - at.len());
    }
    let mut buffer = Buffer::from_text("t.md", &text);
    assert!(buffer.set_mode(mode));
    let mut editor = Editor::with_buffer(buffer);
    editor.windows[0].selections = set_at(&at);
    let id = editor.window().buffer();
    (editor, id)
}

/// The text with `@` where every cursor is.
fn marked(editor: &Editor, id: BufferId) -> String {
    let mut text = text(editor, id);
    for at in cursors(&editor.windows[0]).into_iter().rev() {
        text.insert(at, '@');
    }
    text
}

fn align(start: &str) -> (Result<(), TableError>, String) {
    let (mut editor, id) = editor_in(Mode::Markdown, start);
    editor.begin_undo_group();
    let result = editor.markdown_align_table();
    editor.end_undo_group();
    (result, marked(&editor, id))
}

#[test]
fn the_table_at_the_cursor_is_aligned_and_the_cursor_stays_in_its_cell() {
    let (result, text) = align("text\n|a|b@b|\n|-|:-:|\n|ccc|d|\nafter\n");
    assert_eq!(result, Ok(()));
    assert_eq!(
        text,
        "text\n| a   | b@b  |\n| --- | :-: |\n| ccc |  d  |\nafter\n"
    );
}

#[test]
fn each_table_is_aligned_once_for_all_its_cursors() {
    let (result, text) = align("|a@|b|\n|c|d@|\n\n|x@|\n");
    assert_eq!(result, Ok(()));
    assert_eq!(text, "| a@   | b   |\n| c   | d@   |\n\n| x@   |\n");
}

#[test]
fn a_table_in_fenced_code_is_none() {
    let (result, text) = align("```\n|a@|b|\n```\n");
    assert_eq!(result, Err(TableError::NotInTable));
    assert_eq!(text, "```\n|a@|b|\n```\n");
    let (result, _) = align("```\n|a|\n```\n|b@|\n");
    assert_eq!(result, Ok(()));
}

#[test]
fn a_cursor_outside_tables_is_refused_and_one_after_a_table_follows_it() {
    assert_eq!(align("a@\n|b|\n").0, Err(TableError::NotInTable));
    let (result, text) = align("|b@|\nafter@\n");
    assert_eq!(result, Ok(()));
    assert_eq!(text, "| b@   |\nafter@\n");
}

#[test]
fn crlf_rows_keep_their_line_breaks() {
    let (result, text) = align("|a@|bb|\r\n|c|d|\r\nx\r\n");
    assert_eq!(result, Ok(()));
    assert_eq!(text, "| a@   | bb  |\r\n| c   | d   |\r\nx\r\n");
}

#[test]
fn an_aligned_table_is_left_as_it_is() {
    let (mut editor, id) = editor_in(Mode::Markdown, "| a@   |\n");
    let revision = editor.current().1.revision();
    assert_eq!(editor.markdown_align_table(), Ok(()));
    assert_eq!(editor.current().1.revision(), revision);
    assert_eq!(marked(&editor, id), "| a@   |\n");
}

#[test]
fn one_undo_takes_the_alignment_back() {
    let start = "|a|\n|bbbb@|\n";
    let (mut editor, id) = editor_in(Mode::Markdown, start);
    editor.begin_undo_group();
    editor.markdown_align_table().unwrap();
    editor.end_undo_group();
    editor.undo().unwrap();
    assert_eq!(text(&editor, id), start.replace('@', ""));
}

#[test]
fn only_markdown_aligns_and_a_read_only_buffer_refuses() {
    let (mut editor, _) = editor_in(Mode::Fundamental, "|a@|\n");
    assert_eq!(editor.markdown_align_table(), Err(TableError::NotInTable));
    // Text that is not UTF-8 makes a buffer read-only.
    let mut buffer = Buffer::from_bytes("t.md", b"|a|\xff\n");
    assert!(buffer.set_mode(Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    assert!(matches!(
        editor.markdown_align_table(),
        Err(TableError::Edit(EditError::ReadOnly(_)))
    ));
}
