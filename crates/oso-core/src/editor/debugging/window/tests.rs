//! The buffer of a program's calls: what is kept as it is written again, and its place in a window.
//!
//! Must not depend on: the host.

use super::*;
use crate::window::ViewSize;

const TEXT: &str = "stopped\nStack\n> total\n  main\n";

fn shown() -> (Editor, BufferId, WindowId) {
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(12, 40));
    let id = editor.add_debug_window(Path::new("/w/shop"));
    let window = editor.window().id();
    editor.show_in(window, id);
    editor.write_debug_window(id, TEXT, &[(8..13, Highlight::SessionQuiet)]);
    (editor, id, window)
}

fn row(editor: &Editor) -> usize {
    let (window, buffer) = editor.current();
    let cursor = window.selections.primary().cursor;
    buffer.text().offset_to_point(cursor).row
}

#[test]
fn it_is_withheld_and_named_by_the_project_and_has_its_faces() {
    let (editor, id, _) = shown();
    let buffer = editor.buffer(id).unwrap();
    assert_eq!(buffer.name(), "*debug: shop*");
    assert!(buffer.withheld_from_agents());
    assert!(!buffer.wraps());
    let faces = buffer.highlights().unwrap();
    assert_eq!(faces.at(8), Some(Highlight::SessionQuiet));
    assert_eq!(faces.at(0), None);
}

#[test]
fn a_cursor_stays_on_its_row_as_the_text_is_written_again() {
    let (mut editor, id, window) = shown();
    editor.put_on_debug_row(window, 3);
    editor.write_debug_window(id, "stopped\nStack\n> add\n  total\n  main\n", &[]);
    assert_eq!(row(&editor), 3);
    editor.write_debug_window(id, "ended\n", &[]);
    assert_eq!(row(&editor), 0, "the last line with text");
    editor.write_debug_window(id, "", &[]);
    assert_eq!(row(&editor), 0);
}

#[test]
fn another_buffer_is_neither_written_nor_shown_in_its_place() {
    let (mut editor, id, window) = shown();
    let output = editor.add_debug_output(Path::new("/w/shop"));
    editor.write_debug_window(output, "no", &[]);
    assert_eq!(editor.buffer(output).unwrap().text().len(), 0);
    assert!(editor.turn_debug_window(window, output));
    assert_eq!(editor.window().buffer(), output);
    assert!(editor.turn_debug_window(window, id));
    let other = editor.add_buffer(Buffer::from_text("notes", "mine"));
    assert!(!editor.turn_debug_window(window, other));
    assert_eq!(editor.window().buffer(), id);
}
