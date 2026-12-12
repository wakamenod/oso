//! Markdown's `C-c C-c` through the [`Dispatcher`] (ADR 0286, PR 2): the table at point
//! aligned with a full-width cell, the cursor kept in its cell, one undo step, and the message
//! outside a table.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::selection::SelectionSet;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send};

fn on(text: &str, at: usize) -> (Dispatcher, Editor) {
    let mut buffer = Buffer::from_text("notes.md", text);
    assert!(buffer.set_mode(Mode::Markdown));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 60));
    editor.current_mut().0.selections = SelectionSet::new(at);
    (Dispatcher::new(), editor)
}

fn text(editor: &Editor) -> String {
    let rope = editor.current().1.text();
    rope.chunks_in_range(0..rope.len()).collect()
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

#[test]
fn c_c_c_c_aligns_the_table_at_point_and_one_undo_takes_it_back() {
    let start = "|名前|n|\n|:-|-:|\n|ab|10|\n";
    let (mut d, mut editor) = on(start, start.find("ab").unwrap() + 1);
    send(&mut d, &mut editor, "C-c C-c");
    let aligned = "| 名前 |   n |\n| :--- | --: |\n| ab   |  10 |\n";
    assert_eq!(text(&editor), aligned);
    assert_eq!(cursors(&editor), [aligned.find("ab").unwrap() + 1]);
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), start);
}

#[test]
fn c_c_c_c_outside_a_table_says_so() {
    let (mut d, mut editor) = on("text\n|a|\n", 1);
    send(&mut d, &mut editor, "C-c C-c");
    assert_eq!(echo(&editor), "Not in a table");
    assert_eq!(text(&editor), "text\n|a|\n");
}
