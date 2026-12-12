//! Markdown's `C-c '` through the [`Dispatcher`] (ADR 0286, PR 3): the fenced code block at
//! point opened in a buffer of its language, typed in, and written back with `C-x C-s` and
//! `C-c '`, or dropped with `C-c C-k`; the message outside a block.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::{Editor, Status};
use oso_core::selection::SelectionSet;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::{cursors, send};

const START: &str = "# Notes\n\n```rust\nfn main() {}\n```\n";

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
fn c_c_quote_edits_the_block_and_writes_it_back() {
    let (mut d, mut editor) = on(START, START.find("main").unwrap());
    let source = editor.current().0.buffer();
    send(&mut d, &mut editor, "C-c '");
    assert_eq!(editor.current().1.name(), "*Code: notes.md [rust]*");
    assert_eq!(editor.current().1.mode(), Mode::Rust);
    assert_eq!(text(&editor), "fn main() {}\n");
    assert_eq!(cursors(&editor), ["fn ".len()]);
    send(&mut d, &mut editor, "C-e x");
    // `C-x C-s` writes back and stays.
    send(&mut d, &mut editor, "C-x C-s");
    assert_eq!(echo(&editor), "Code written back into its block");
    assert_eq!(editor.current().1.name(), "*Code: notes.md [rust]*");
    send(&mut d, &mut editor, "y C-c '");
    assert_eq!(editor.current().0.buffer(), source);
    let written = "# Notes\n\n```rust\nfn main() {}xy\n```\n";
    assert_eq!(text(&editor), written);
    assert_eq!(cursors(&editor), [written.find("xy").unwrap() + 2]);
    // Each write back is a step of its own in the source.
    send(&mut d, &mut editor, "C-z");
    assert_eq!(text(&editor), "# Notes\n\n```rust\nfn main() {}x\n```\n");
}

#[test]
fn c_c_c_k_drops_the_code() {
    let (mut d, mut editor) = on(START, START.find("main").unwrap());
    let source = editor.current().0.buffer();
    send(&mut d, &mut editor, "C-c ' z C-c C-k");
    assert_eq!(editor.current().0.buffer(), source);
    assert_eq!(text(&editor), START);
    assert!(editor.buffer_named("*Code: notes.md [rust]*").is_none());
}

#[test]
fn c_c_quote_outside_a_block_says_so() {
    let (mut d, mut editor) = on(START, 1);
    send(&mut d, &mut editor, "C-c '");
    assert_eq!(echo(&editor), "Not in a fenced code block");
    assert_eq!(text(&editor), START);
}
