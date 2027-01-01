//! When a query-replace's line asks, so that the host draws its answers' keys beside it
//! (ADR 0113, ADR 0301).
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use super::ReplaceAnswer::{self, All, Help, Replace, Skip};
use crate::buffer::Buffer;
use crate::editor::{Editor, Status};
use crate::window::ViewSize;

/// Answers, as a key does: a command of its own.
fn answer(editor: &mut Editor, answer: ReplaceAnswer) {
    editor.begin_undo_group();
    editor.replace_answer(answer);
    editor.end_undo_group();
}

/// Whether the host draws the answers' keys beside the line: while the line that shows asks, as
/// its own words cannot say, for a message may hold them.
#[test]
fn the_line_asks_until_a_message_the_keys_or_the_rest_take_it() {
    let asks = |editor: &Editor| {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        status.replace_asks
    };
    let text = "foo bar foo foo foo";
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_view_size(ViewSize::new(10, 80));
    assert!(!asks(&editor));
    editor.begin_undo_group();
    editor.replace_begin("foo", "baz", false).unwrap();
    editor.end_undo_group();
    assert!(asks(&editor));
    answer(&mut editor, Replace);
    assert!(asks(&editor), "the next match");
    editor.message("Saved elsewhere");
    assert!(asks(&editor), "news waits for the answers");
    editor.begin_command();
    editor.message("Query replacing foo with baz:");
    editor.end_command();
    assert!(!asks(&editor), "a command's message has the row");
    editor.set_toasts(true);
    assert!(asks(&editor), "the search card keeps its line");
    answer(&mut editor, Help);
    assert!(!asks(&editor), "the line shows every key");
    answer(&mut editor, Skip);
    assert!(asks(&editor));
    answer(&mut editor, All);
    assert!(!asks(&editor));
}
