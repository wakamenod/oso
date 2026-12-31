//! Where the conditions stand in a window.
//!
//! Must not depend on: the host.

use super::*;
use crate::buffer::{Buffer, Condition};
use crate::display_map::TabWidth;
use crate::editor::wrap_tests::settle;
use crate::load::decode_all;
use crate::window::ViewSize;

/// An editor on `text`, 4 rows of 20 cells, one of them the gutter's, with `conditions` at their rows.
fn on(text: &str, conditions: &[(usize, &str)]) -> Editor {
    let mut buffer = Buffer::visiting("/w/a.rs".into());
    buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
    for (row, condition) in conditions {
        buffer.toggle_breakpoint(*row);
        buffer.set_breakpoint_condition(*row, Condition::new(condition));
    }
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(4, 20));
    editor
}

/// Each condition's row and column in the text area, and what shows of it.
fn shown(editor: &Editor) -> Vec<(usize, usize, String)> {
    let mut cells = ConditionCells::default();
    let area = editor.tiled_regions().text;
    editor.condition_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    (cells.shown.iter())
        .map(|(at, text)| {
            let text = &cells.text[text.clone()];
            assert_eq!((at.columns, at.rows), (text.chars().count(), 1));
            assert!(at.column + at.columns <= area.column + area.columns);
            (at.row - area.row, at.column - area.column, text.to_owned())
        })
        .collect()
}

fn at(row: usize, column: usize, text: &str) -> (usize, usize, String) {
    (row, column, text.into())
}

#[test]
fn a_condition_stands_behind_its_line_and_is_cut_at_the_edge() {
    let text = "one\ntwo\n0123456789\n0123456789abc\nfive\n";
    let set = [(0, "i == 5"), (2, "i == 5"), (3, "i"), (4, "below")];
    let mut editor = on(text, &set);
    // The last one is below the window; the line above it leaves four cells, enough for all of it.
    assert_eq!(
        shown(&editor),
        [
            at(0, 5, "if i == 5"),
            at(2, 12, "if i =\u{203a}"),
            at(3, 15, "if i")
        ]
    );
    let id = editor.window().buffer();
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.set_breakpoint_condition(0, Condition::new("w == \"\u{8336}\u{7897}\""));
    buffer.set_breakpoint_condition(3, Condition::new("i == 5"));
    assert_eq!(
        shown(&editor),
        [at(0, 5, "if w == \"??\""), at(2, 12, "if i =\u{203a}")],
        "four cells are too few for more"
    );
}

#[test]
fn a_wrapped_line_has_it_on_its_last_row_and_a_folded_one_not_at_all() {
    let mut editor = on("word word word word word\nk\n", &[(0, "i")]);
    let id = editor.window().buffer();
    assert!(editor.set_wraps(id, true));
    settle(&mut editor);
    let of = shown(&editor);
    assert_eq!((of.len(), of[0].0, &*of[0].2), (1, 1, "if i"));

    let mut editor = on(
        "one\ntwo\nthree\nfour\n",
        &[(0, "a"), (1, "b"), (2, "c"), (3, "d")],
    );
    let id = editor.window().buffer();
    assert!(editor.fold(id, 3..13, "\u{2026}"));
    assert_eq!(shown(&editor), [at(1, 6, "if d")]);
}
