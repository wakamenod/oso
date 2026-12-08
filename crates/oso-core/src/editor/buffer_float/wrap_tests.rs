//! Tests of a float's long lines (ADR 0193): a buffer that wraps wraps them at the float's
//! width, from its left edge, as a tiled window does, and wrapping turned on while it shows
//! takes effect at once.
//!
//! Must not depend on: threads or the file system.

use super::tests::{RESULTS, editor_with};
use super::*;
use crate::editor::Quit;
use crate::minibuffer::Kind;
/// A line of 300 ASCII cells and one of 150 wide characters, 300 cells too.
fn long_lines() -> String {
    format!("{}\n{}\n", "a".repeat(300), "\u{3042}".repeat(150))
}

/// Asserts that each row the float shows of `text`'s lines fits in its text area, from its left
/// edge, and that each long line takes more than one row.
fn assert_rows_fit(editor: &mut Editor, text: &str) {
    crate::editor::wrap_tests::settle(editor);
    editor.follow_cursor();
    let inner = editor.buffer_float_layout().unwrap().inner;
    let mut screen = Screen::default();
    editor.buffer_float_screen(&mut screen);
    assert_eq!(screen.left(), 0, "it does not scroll sideways");
    let lines: Vec<&str> = text.lines().collect();
    for row in screen.rows() {
        let Some(line) = lines.get(row.line) else {
            continue;
        };
        let end = match row.continues {
            true => row.end_column,
            false => crate::minibuffer::cells_of(line),
        };
        assert!(
            end - row.column <= inner.columns,
            "line {} from column {} takes {} cells of {}",
            row.line,
            row.column,
            end - row.column,
            inner.columns
        );
    }
    for line in 0..lines.len() {
        let rows = screen.rows().iter().filter(|row| row.line == line).count();
        assert!(rows > 1, "line {line} wraps");
    }
}

#[test]
fn a_buffer_that_wraps_wraps_its_long_lines_at_the_floats_width() {
    let text = long_lines();
    let (mut editor, id) = editor_with(&text);
    // As its owner does, before it opens.
    assert!(editor.set_wraps(id, true));
    editor.open_buffer_float(id, RESULTS).unwrap();
    assert_rows_fit(&mut editor, &text);
}

#[test]
fn wrapping_turned_on_while_it_shows_wraps_it_at_once() {
    let text = long_lines();
    let (mut editor, id) = editor_with(&text);
    editor.open_buffer_float(id, RESULTS).unwrap();
    // Not selected, so that only `set_wraps` brings its window along.
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    assert!(editor.set_wraps(id, true));
    let index = editor.buffer_float_index().unwrap();
    assert!(editor.windows[index].wrap_map().is_some(), "it wraps now");
    assert_eq!(editor.quit(), Quit::Prompt);
    assert_rows_fit(&mut editor, &text);
}
