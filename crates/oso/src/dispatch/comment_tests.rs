//! The comment commands through the [`Dispatcher`] with their keys (ADR 0224): `M-;` with and
//! without a region and with `C-u`, `C-x C-;` moving on, several cursors and one undo step.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::selection::{Selection, SelectionSet};
use oso_core::window::{Scroll, ViewSize};

use super::Dispatcher;

/// A dispatcher and an editor showing `marked` in `mode`, with a cursor at each `|`, which is
/// taken out.
fn at(mode: Mode, marked: &str) -> (Dispatcher, Editor) {
    let text = marked.replace('|', "");
    let mut buffer = Buffer::from_bytes("test", text.as_bytes());
    assert!(buffer.set_mode(mode));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(10, 40));
    let mut cursors = Vec::new();
    for (index, _) in marked.match_indices('|') {
        cursors.push(Selection::at(index - cursors.len()));
    }
    let set = SelectionSet::from_parts(cursors, 0).unwrap();
    editor.restore_positions(set, Scroll::default());
    (Dispatcher::new(), editor)
}

fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str) {
    let keys: KeySequence = keys.parse().unwrap();
    dispatcher.handle_keys(editor, keys.0);
}

/// The text with `|` at each cursor.
fn marked(editor: &Editor) -> String {
    let mut text = editor.current().1.text().to_string();
    let cursors: Vec<_> = (editor.window().selections.iter())
        .map(|s| s.cursor)
        .collect();
    for at in cursors.into_iter().rev() {
        text.insert(at, '|');
    }
    text
}

#[test]
fn m_semicolon_adds_goes_to_and_with_c_u_kills_a_comment() {
    let (mut d, mut editor) = at(Mode::Rust, "|f();\n");
    send(&mut d, &mut editor, "M-;");
    assert_eq!(marked(&editor), "f(); // |\n");
    send(&mut d, &mut editor, "x C-a M-;");
    assert_eq!(marked(&editor), "f(); // |x\n");
    send(&mut d, &mut editor, "C-u M-;");
    assert_eq!(marked(&editor), "f();|\n");
}

#[test]
fn m_semicolon_toggles_a_shown_region() {
    let (mut d, mut editor) = at(Mode::Ruby, "|a\nb\n");
    send(&mut d, &mut editor, "C-SPC C-n C-n M-;");
    assert_eq!(editor.current().1.text().to_string(), "# a\n# b\n");
    send(&mut d, &mut editor, "C-x C-x M-;");
    assert_eq!(editor.current().1.text().to_string(), "a\nb\n");
}

#[test]
fn c_x_c_semicolon_comments_lines_in_turn_as_one_undo_step_each() {
    let (mut d, mut editor) = at(Mode::Rust, "|a\n|b\nc\nd\n");
    send(&mut d, &mut editor, "C-x C-;");
    assert_eq!(marked(&editor), "// a\n|// b\n|c\nd\n");
    send(&mut d, &mut editor, "C-x C-;");
    assert_eq!(marked(&editor), "// a\nb\n|// c\n|d\n");
    send(&mut d, &mut editor, "C-z");
    assert_eq!(editor.current().1.text().to_string(), "// a\n// b\nc\nd\n");
}
