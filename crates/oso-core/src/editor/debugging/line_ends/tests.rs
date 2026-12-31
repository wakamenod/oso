//! Where conditions and values stand behind the lines of a window.
//!
//! Must not depend on: the host.

use super::*;
use crate::buffer::{Buffer, Condition};
use crate::display_map::TabWidth;
use crate::editor::DebugRows;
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

/// The row and column in the text area of each text behind a line, and what shows of it.
fn shown(editor: &Editor) -> Vec<(usize, usize, String)> {
    let mut cells = LineEndCells::default();
    let area = editor.tiled_regions().text;
    editor.line_end_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    (cells.shown.iter())
        .map(|(at, text, kind)| {
            let text = &cells.text[text.clone()];
            let takes: usize = text.chars().map(|c| drawn(c).1).sum();
            assert_eq!((at.columns, at.rows), (takes, 1));
            assert_eq!(text == "*", *kind == LineEnd::Changed);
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
        [
            at(0, 5, "if w == \"\u{8336}\u{7897}\""),
            at(2, 12, "if i =\u{203a}")
        ],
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

/// A name, its value, and whether that changed.
type Value<'a> = (&'a str, &'a str, bool);

/// Shows `values` behind their rows.
fn stand(editor: &mut Editor, values: &[(usize, &[Value<'_>])]) {
    let of = |(name, value, changed): &Value<'_>| LineValue {
        name: (*name).into(),
        value: (*value).into(),
        changed: *changed,
    };
    let values = (values.iter())
        .map(|(row, values)| (*row, values.iter().map(of).collect()))
        .collect();
    let rows = DebugRows {
        values,
        ..DebugRows::default()
    };
    let id = editor.window().buffer();
    editor.set_debug_rows(vec![(id, rows)]);
}

#[test]
fn values_stand_behind_a_condition_with_the_mark_of_a_change() {
    let mut editor = on("a\nb\nc\nd\n", &[(1, "i"), (2, "i > 1")]);
    editor.set_view_size(ViewSize::new(5, 40));
    let two = [("i", "5", false), ("sum", "42", true)];
    stand(
        &mut editor,
        &[(0, &two), (1, &two), (3, &two[1..]), (9, &two)],
    );
    assert_eq!(
        shown(&editor),
        [
            at(0, 3, "i = 5"),
            at(0, 10, "*"),
            at(0, 11, "sum = 42"),
            at(1, 3, "if i"),
            at(1, 9, "i = 5"),
            at(1, 16, "*"),
            at(1, 17, "sum = 42"),
            at(2, 3, "if i > 1"),
            at(3, 3, "*"),
            at(3, 4, "sum = 42"),
        ]
    );
}

#[test]
fn a_value_is_cut_at_its_bound_and_at_the_edge_and_none_comes_after_a_cut_one() {
    let mut editor = on("a\nb\nc\nd\n", &[]);
    editor.set_view_size(ViewSize::new(5, 60));
    let long = "x".repeat(30);
    let whole = "y".repeat(VALUE_CELLS);
    // Each takes two cells: the bound falls on half of one.
    let wide = "\u{8336}".repeat(13);
    stand(
        &mut editor,
        &[
            (0, &[("a", &long, false), ("b", "1", false)]),
            (1, &[("a", &whole, false)]),
            (2, &[("a", &wide, false)]),
            (3, &[("a\u{200b}", "e\u{301}\t", false)]),
        ],
    );
    let cut = "x".repeat(VALUE_CELLS - 1);
    let narrow = "\u{8336}".repeat(11);
    assert_eq!(
        shown(&editor),
        [
            at(0, 3, &format!("a = {cut}\u{203a}")),
            at(0, 33, "b = 1"),
            at(1, 3, &format!("a = {whole}")),
            at(2, 3, &format!("a = {narrow}\u{203a}")),
            at(3, 3, "a? = e\u{301}?"),
        ]
    );
    editor.set_view_size(ViewSize::new(5, 19));
    let changed = [("a", "12345678901", false), ("b", "1", true)];
    // The second line's other one has room for the mark and five cells more: too few, so that not even the mark shows.
    let last = [("a", "1234", false), ("bcdef", "1", true)];
    stand(&mut editor, &[(0, &changed), (1, &last)]);
    let of = shown(&editor);
    assert_eq!(of[0], at(0, 3, "a = 12345678901"));
    assert_eq!(of[1..], [at(1, 3, "a = 1234")]);
}
