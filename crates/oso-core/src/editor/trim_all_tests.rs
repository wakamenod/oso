//! The tests of `[save] trim-whitespace = "all"` (ADR 0113, as amended): a save cleans the
//! whole buffer by the same rules as the edited lines, at once or through a scan on a thread.
//!
//! Must not depend on: threads or the file system; a test runs the scan itself.

use std::path::PathBuf;

use super::trim_tests::{edit, large, put_cursor, save, stamp, text, visiting};
use super::{Editor, SaveRefused, TrimOnSave};
use crate::buffer::{Buffer, ReadOnly};
use crate::display_map::TabWidth;
use crate::load::decode_all;

/// An editor visiting `content`, with `[save] trim-whitespace = "all"`.
fn visiting_all(name: &str, content: &str) -> Editor {
    let mut editor = visiting(name, content);
    editor.set_trim_whitespace(TrimOnSave::All);
    editor
}

#[test]
fn with_all_a_save_cleans_the_lines_not_edited_too() {
    let mut editor = visiting_all("notes.txt", "a  \nb  \nc\t\n\n\n");
    put_cursor(&mut editor, 0);
    edit(&mut editor, 4..5, "B");
    assert_eq!(save(&mut editor), Ok(true));
    assert_eq!(text(&editor), "a\nB\nc\n");
    assert_eq!(editor.take_save_jobs().len(), 1);
    // The cleanup and the edit's own step undo apart.
    editor.undo().unwrap();
    assert_eq!(text(&editor), "a  \nB  \nc\t\n\n\n");
}

#[test]
fn with_all_markdown_keeps_two_spaces_after_text() {
    let mut editor = visiting_all("README.md", "x  \ny \n  \nz\n");
    put_cursor(&mut editor, 0);
    edit(&mut editor, 11..11, "!");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "x  \ny\n\nz!\n");
}

#[test]
fn with_all_whitespace_before_a_cursor_on_its_line_stays() {
    // The cursor is on a line no edit touched.
    let mut editor = visiting_all("notes.txt", "a  \nfoo  \nb  \n");
    edit(&mut editor, 0..0, "x");
    put_cursor(&mut editor, 9);
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "xa\nfoo \nb\n");
    // What it kept is cleaned by the next save once the cursor has left the line.
    let id = editor.window().buffer();
    editor.save_finished(id, editor.current().1.content_id(), stamp());
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "y");
    save(&mut editor).unwrap();
    assert_eq!(text(&editor), "yxa\nfoo\nb\n");
}

#[test]
fn with_all_a_read_only_buffer_is_not_saved_or_cleaned() {
    let mut buffer = Buffer::visiting(PathBuf::from("/nowhere/notes.txt"));
    let mut snapshot = decode_all(b"a  \n", TabWidth::default());
    snapshot.done = false;
    buffer.apply_load(snapshot);
    let mut editor = Editor::with_buffer(buffer);
    editor.set_trim_whitespace(TrimOnSave::All);
    assert_eq!(
        save(&mut editor),
        Err(SaveRefused::ReadOnly(ReadOnly::Loading))
    );
    assert_eq!(text(&editor), "a  \n");
}

#[test]
fn with_all_a_large_buffer_is_scanned_on_a_thread_and_again_after_an_edit() {
    // The file read is past the budget; the edit is one character.
    let read = large();
    let mut editor = visiting_all("notes.txt", &read);
    put_cursor(&mut editor, 0);
    edit(&mut editor, 0..0, "x");
    assert_eq!(save(&mut editor), Ok(false));
    let id = editor.window().buffer();
    assert!(editor.trim_waits(id));
    assert!(editor.take_save_jobs().is_empty());
    let report = editor.take_trim_jobs().pop().unwrap().run();
    // An edit meanwhile: the scan runs again over the whole buffer.
    let end = text(&editor).len();
    edit(&mut editor, end..end, "end \n");
    assert_eq!(editor.trim_reported(report), None);
    let report = editor.take_trim_jobs().pop().unwrap().run();
    assert!(
        editor
            .trim_reported(report)
            .is_some_and(|went| went.refused.is_none())
    );
    assert_eq!(
        text(&editor),
        format!("x{}end\n", read.replace(" \n", "\n"))
    );
    assert_eq!(editor.take_save_jobs().len(), 1);
    // The cleanup is one step.
    editor.undo().unwrap();
    assert_eq!(text(&editor), format!("x{read}end \n"));
}
