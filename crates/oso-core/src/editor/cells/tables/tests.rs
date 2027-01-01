//! Tests of the tables that windows show (ADR 0384, step 3): what is lined up, and that search, the region,
//! clicks, copying and the cursor go by the text and never by the padding.
//!
//! Must not depend on: `command` or `keymap`.

use super::*;
use crate::buffer::{Buffer, Mode, Replacement};
use crate::editor::MatchCells;
use crate::editor::edit_tests::set_at;
use crate::frame::CellRect;
use crate::kill::Direction;
use crate::selection::{MarkActive, Selection, SelectionSet};
use crate::window::ViewSize;

/// `商品    │ 数`, `紅茶    │ 12`, `ほうじ茶│  3`.
const TEA: &str = "商品,数\n紅茶,12\nほうじ茶,3\n";
const COLUMN: usize = 8;

fn editor(text: &str) -> Editor {
    let mut buffer = Buffer::from_text("a.csv", text);
    assert!(buffer.set_mode(Mode::Csv));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_view_size(ViewSize::new(6, 60));
    editor.line_up_tables();
    editor
}

fn cell(row: usize, column: usize, columns: usize) -> CellRect {
    CellRect {
        row,
        column,
        rows: 1,
        columns,
    }
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

fn shown_at(editor: &Editor) -> (usize, usize) {
    let (window, buffer) = editor.current();
    let point = window.cursor_point(&buffer.drawn());
    (point.row, point.column)
}

#[test]
fn a_search_finds_the_text_and_marks_it_where_it_shows() {
    let mut editor = editor(TEA);
    editor.isearch_begin(false, false);
    editor.isearch_add("12");
    assert_eq!(cursor(&editor), TEA.find("12").unwrap() + 2);
    let mut cells = MatchCells::default();
    editor.isearch_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    assert_eq!(cells.current, [cell(1, COLUMN + 1, 2)]);
    // No blank of the padding is found.
    editor.isearch_exit();
    editor.current_mut().0.selections = SelectionSet::new(0);
    editor.isearch_begin(false, false);
    editor.isearch_add(" ");
    assert_eq!(cursor(&editor), 0);
}

#[test]
fn a_region_and_what_is_copied_of_it_are_the_text() {
    let mut editor = editor(TEA);
    let start = TEA.find("紅茶").unwrap();
    let end = TEA.find("12").unwrap();
    let selection = Selection {
        mark: Some(start),
        ..Selection::at(end)
    };
    let selections = &mut editor.current_mut().0.selections;
    *selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
    selections.set_mark_active(MarkActive::Active);
    let mut cells = Vec::new();
    editor.region_cells(editor.tiled().0.id(), &editor.screen_now(), &mut cells);
    // To the line between the columns, over the blanks it goes past.
    assert_eq!(cells, [cell(1, 0, COLUMN + 1)]);
    editor
        .kill(std::iter::once(start..end), Direction::Forward, true)
        .unwrap();
    let copied = editor.kill_ring().get(0).unwrap().joined();
    assert_eq!(copied.to_string(), "紅茶,");
}

#[test]
fn a_click_goes_to_the_text_under_it_and_on_blanks_to_the_end_of_the_field() {
    let mut editor = editor(TEA);
    let id = editor.tiled().0.id();
    let places = [
        // On the `2` of `12`, and on the blanks after `紅茶`, and on those before `3`.
        ((1, COLUMN + 2), TEA.find("12").unwrap() + 1),
        ((1, 6), TEA.find(",12").unwrap()),
        ((2, COLUMN + 1), TEA.find("3\n").unwrap()),
    ];
    for ((row, column), at) in places {
        let (y, x) = (row as u32, column as u32);
        editor.click_point(id, y, x);
        assert_eq!(cursor(&editor), at, "{row}:{column}");
    }
}

#[test]
fn a_cursor_at_a_fields_end_shows_after_its_text() {
    let mut editor = editor(TEA);
    let end = TEA.find(",12").unwrap();
    editor.current_mut().0.selections = SelectionSet::new(end);
    assert_eq!(shown_at(&editor), (1, 4));
    // At a number's start, on its first digit.
    editor.current_mut().0.selections = SelectionSet::new(end + 1);
    assert_eq!(shown_at(&editor), (1, COLUMN + 1));
}

#[test]
fn typing_keeps_the_line_lined_up_in_the_same_command() {
    let mut editor = editor(TEA);
    let id = editor.window().buffer();
    let end = TEA.find(",12").unwrap();
    editor.current_mut().0.selections = SelectionSet::new(end);
    editor.begin_command();
    let edit = Replacement {
        range: end..end,
        text: "x",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.end_command();
    editor.follow_cursor();
    let drawn = editor.current().1.drawn();
    let bar = editor.current().1.text().to_string().find(",12").unwrap();
    assert_eq!(drawn.offset_to_display_point(bar).column, COLUMN);
}

#[test]
fn only_lines_in_view_and_a_few_around_are_lined_up() {
    let text = format!("a,b\n{}", "xx,1\n".repeat(500));
    let mut editor = editor(&text);
    let padded = |editor: &Editor| -> Vec<usize> {
        let drawn = editor.current().1.drawn();
        let text = editor.current().1.text();
        (0..text.line_count() - 1)
            .filter(|&line| {
                drawn
                    .separator_at(text.line_start(line) + if line == 0 { 1 } else { 2 })
                    .is_some()
            })
            .collect()
    };
    assert_eq!(padded(&editor), (0..10).collect::<Vec<_>>());
    let far = editor.current().1.text().line_start(300);
    editor.current_mut().0.selections = SelectionSet::new(far);
    editor.follow_cursor();
    editor.line_up_tables();
    // Those of the view before stay, as nothing of them changed, and none between is read.
    let lines = padded(&editor);
    assert!(lines.contains(&300));
    let near = |line: &usize| *line < 10 || line.abs_diff(300) <= 6 + 2 * AROUND;
    assert!(lines.iter().all(near), "{lines:?}");
    assert!(!editor.line_up_tables(), "nothing is done again");
}

#[test]
fn going_up_and_down_keeps_to_the_column_as_it_shows() {
    let mut editor = editor(TEA);
    let widths = editor.cell_widths();
    let mut go = |from: usize, n: isize| {
        editor.current_mut().0.selections = set_at(&[from]);
        let shown = editor.table_to_move_in(n).unwrap();
        let (window, _) = editor.current_mut();
        window
            .selections
            .update(|selection| crate::motion::move_lines(&shown, selection, n, widths));
        cursor(&editor)
    };
    // From the last digit of `12` to that of `3`, and from a name's start to a name's start.
    let twelve = TEA.find("12").unwrap();
    assert_eq!(go(twelve + 1, 1), TEA.find("3\n").unwrap());
    assert_eq!(go(TEA.find("紅茶").unwrap(), 1), TEA.find("ほ").unwrap());
    // Far over the edge of what is in view.
    let text = format!("a,b\n{}", "xx,1\n".repeat(500));
    let mut far = super::tests::editor(&text);
    let shown = far.table_to_move_in(400).unwrap();
    assert!(
        shown
            .separator_at(far.current().1.text().line_start(400) + 2)
            .is_some()
    );
}
