//! Tests of a click moving point (ADR 0183): where a cell of a window's text puts it, found by
//! its pixel row (ADR 0246), and what it does to the cursors, the region, the mark ring and the
//! goal.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::buffer::Buffer;
use crate::display_map::Block;
use crate::editor::Editor;
use crate::editor::wrap_tests::settle;
use crate::frame::{FrameSize, PixelGrid, Way};
use crate::selection::{Goal, MarkActive, Selection, SelectionSet};
use crate::window::{Screen, WindowId};

fn editor(text: &str) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", text));
    editor.set_frame_size(FrameSize {
        rows: 12,
        columns: 40,
    });
    editor.set_pixel_grid(PixelGrid::new(10.0, ROW as f32));
    editor
}

/// A row's height in pixels.
const ROW: u32 = 20;

/// A pixel inside row `row`, neither its first nor its last.
fn inside(row: usize) -> u32 {
    u32::try_from(row).unwrap() * ROW + 7
}

fn selected(editor: &Editor) -> WindowId {
    editor.window().id()
}

fn cursor(editor: &Editor, id: WindowId) -> usize {
    editor.window_by_id(id).unwrap().selections.primary().cursor
}

/// Clicks the selected window at `row`, `column` of its text and returns point.
fn click(editor: &mut Editor, row: usize, column: usize) -> usize {
    click_at(editor, inside(row), column)
}

/// Clicks the selected window at pixel `y`, `column` of its text and returns point.
fn click_at(editor: &mut Editor, y: u32, column: usize) -> usize {
    let id = selected(editor);
    // Inside the cell, by its left pixel.
    let x = editor.cell_widths()[0] * u32::try_from(column).expect("a column");
    assert!(editor.click_point(id, y, x));
    cursor(editor, id)
}

#[test]
fn a_click_puts_point_on_the_cell_under_it() {
    let mut editor = editor("abc\ndefgh\n");
    assert_eq!(click(&mut editor, 1, 2), 6);
    assert_eq!(click(&mut editor, 0, 0), 0);
}

#[test]
fn past_a_lines_end_point_goes_to_its_end_and_below_the_last_row_to_the_buffers() {
    let mut editor = editor("ab\ncdef\nlast");
    assert_eq!(click(&mut editor, 0, 30), 2);
    assert_eq!(click(&mut editor, 1, 30), 7);
    assert_eq!(click(&mut editor, 2, 30), 12);
    assert_eq!(click(&mut editor, 8, 0), 12);
}

#[test]
fn a_character_of_several_cells_takes_point_to_its_start() {
    // `漢` takes columns 1 and 2, the tab columns 0 to 7.
    let mut editor = editor("a漢b\n\tx\n");
    assert_eq!(click(&mut editor, 0, 2), 1);
    assert_eq!(click(&mut editor, 0, 3), 4);
    assert_eq!(click(&mut editor, 1, 5), 6);
    assert_eq!(click(&mut editor, 1, 8), 7);
}

#[test]
fn a_click_leaves_one_cursor_with_the_region_hidden_the_ring_kept_and_no_goal() {
    let mut editor = editor("one two\nthree four\n");
    let mut set = SelectionSet::from_parts(
        vec![
            Selection {
                cursor: 2,
                mark: Some(0),
                goal: Some(Goal::Column(2)),
            },
            Selection::at(10),
        ],
        0,
    )
    .unwrap();
    set.push_primary_mark(5);
    set.set_mark_active(MarkActive::Active);
    editor.current_mut().0.selections = set;
    let ring: Vec<usize> = editor.window().selections.mark_ring().iter().collect();
    let mark = editor.window().selections.primary().mark;
    assert_eq!(click(&mut editor, 1, 3), 11);
    let selections = &editor.window().selections;
    assert_eq!(selections.len(), 1, "extra cursors go");
    assert!(!selections.mark_active().is_active(), "the region hides");
    assert_eq!(selections.primary().goal, None);
    assert_eq!(
        selections.primary().mark,
        mark,
        "the mark stays where it was"
    );
    let after: Vec<usize> = selections.mark_ring().iter().collect();
    assert_eq!(after, ring, "no mark is pushed");
}

#[test]
fn a_window_scrolled_sideways_counts_from_its_left_column() {
    let mut editor = editor(&format!("{}\n", "x".repeat(200)));
    let id = selected(&editor);
    editor.current_mut().0.selections = SelectionSet::new(100);
    editor.follow_cursor();
    let left = editor.window().scroll().left;
    assert!(left > 0, "the window scrolled sideways");
    assert_eq!(click(&mut editor, 0, 3), left + 3);
    assert_eq!(editor.window_by_id(id).unwrap().scroll().left, left);
}

#[test]
fn on_a_wrapped_row_point_stays_on_that_row() {
    let words = "word ".repeat(30);
    let mut editor = editor(&words);
    let buffer = editor.window().buffer();
    assert!(editor.set_wraps(buffer, true));
    // A row not wrapped yet draws to the window's edge, and its cells count from its start.
    assert_eq!(click(&mut editor, 1, 2), 42);
    settle(&mut editor);
    let mut screen = Screen::default();
    editor.screen_of(selected(&editor), &mut screen);
    let rows = screen.rows().to_vec();
    assert!(rows.len() > 2 && rows[0].continues, "the line wraps");
    assert_eq!(click(&mut editor, 1, 0), rows[1].start);
    assert_eq!(click(&mut editor, 1, 2), rows[1].start + 2);
    // Past the row's last cell: its last character, not the next row's start.
    assert_eq!(click(&mut editor, 0, 39), rows[1].start - 1);
}

#[test]
fn a_click_on_a_window_not_selected_moves_its_point_and_keeps_the_selection() {
    let mut editor = editor("abc\ndef\nghi\n");
    let upper = selected(&editor);
    let lower = editor.split_window(Way::Down, false).unwrap();
    let x = editor.cell_widths()[0];
    assert!(editor.click_point(lower, inside(2), x));
    assert_eq!(cursor(&editor, lower), 9);
    assert_eq!(cursor(&editor, upper), 0);
    assert_eq!(selected(&editor), upper);
}

#[test]
fn a_window_that_is_not_tiled_takes_no_click() {
    let mut editor = editor("abc\n");
    let lower = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(lower);
    editor.delete_window().unwrap();
    assert!(!editor.click_point(lower, inside(0), 1));
    assert_eq!(cursor(&editor, selected(&editor)), 0);
}

#[test]
fn a_rows_first_and_last_pixels_are_its_own() {
    let mut editor = editor("abc\ndefgh\nij\n");
    assert_eq!(click_at(&mut editor, 0, 1), 1);
    assert_eq!(click_at(&mut editor, ROW - 1, 1), 1);
    assert_eq!(click_at(&mut editor, ROW, 1), 5);
    assert_eq!(click_at(&mut editor, 2 * ROW - 1, 1), 5);
    assert_eq!(click_at(&mut editor, 2 * ROW, 1), 11);
}

#[test]
fn on_a_blocks_row_point_goes_to_the_end_of_its_line_and_below_it_to_the_next() {
    let mut editor = editor("abc\ndefgh\nij\n");
    let buffer = editor.window().buffer();
    let block = Block {
        line: 0,
        height: 2 * ROW,
        key: 1,
    };
    assert!(editor.set_blocks(buffer, 0..4, &[block]));
    // Rows: "abc", the block's, two rows of text tall, "defgh".
    assert_eq!(click(&mut editor, 1, 2), 3);
    assert_eq!(click_at(&mut editor, 3 * ROW - 1, 0), 3);
    assert_eq!(click_at(&mut editor, 3 * ROW, 2), 6);
    // Below the last row: the buffer's end.
    assert_eq!(click(&mut editor, 9, 0), 13);
}

/// Drags the selected window to `row`, `column` of its text; returns whether point moved.
fn drag(editor: &mut Editor, row: usize, column: usize) -> bool {
    let id = selected(editor);
    let x = editor.cell_widths()[0] * u32::try_from(column).expect("a column");
    editor.drag_point(id, inside(row), x)
}

#[test]
fn a_drag_shows_the_region_from_where_the_press_put_point() {
    let mut editor = editor("one two\nthree four\n");
    editor.current_mut().0.selections = SelectionSet::new(3);
    editor.current_mut().0.selections.push_primary_mark(1);
    assert_eq!(click(&mut editor, 0, 4), 4);
    // Within point's cell, nothing shows yet.
    assert!(!drag(&mut editor, 0, 4));
    assert!(!editor.window().selections.mark_active().is_active());
    assert!(drag(&mut editor, 1, 2));
    let selections = &editor.window().selections;
    assert_eq!(selections.mark_active(), MarkActive::Active);
    assert_eq!(
        selections.primary().mark,
        Some(4),
        "the mark is where the press was"
    );
    assert_eq!(selections.primary().cursor, 10);
    let ring: Vec<usize> = selections.mark_ring().iter().collect();
    assert_eq!(ring, vec![1], "the old mark is pushed, as C-SPC pushes it");
    // Later moves keep the mark, back over it too.
    assert!(drag(&mut editor, 0, 1));
    let selections = &editor.window().selections;
    assert_eq!(selections.primary().mark, Some(4));
    assert_eq!(selections.primary().cursor, 1);
    assert_eq!(selections.mark_ring().iter().count(), 1);
    assert_eq!(selections.len(), 1);
}

#[test]
fn a_drag_in_a_window_that_is_not_tiled_does_nothing() {
    let mut editor = editor("abc\ndef\n");
    let lower = editor.split_window(Way::Down, false).unwrap();
    editor.select_window(lower);
    editor.delete_window().unwrap();
    assert!(!editor.drag_point(lower, inside(1), 1));
}

/// An editor on a file's buffer, with a buffer float centred over it on a buffer of
/// numbered lines; the float's window.
fn editor_with_float() -> (Editor, WindowId) {
    use crate::buffer::Mode;
    use crate::frame::{Bound, FloatPlace, Percent};
    let mut editor = editor("file\n");
    let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
    let text: String = (0..20).map(|n| format!("line {n}\n")).collect();
    editor.set_internal_text(id, &text);
    let bound = |max| Bound {
        max,
        share: Percent::new(80),
        least: 0,
    };
    let place = FloatPlace::Centred {
        columns: bound(30),
        rows: bound(8),
    };
    editor.open_buffer_float(id, place).unwrap();
    let float = selected(&editor);
    (editor, float)
}

#[test]
fn the_buffer_float_takes_a_click_and_a_drag_while_it_shows() {
    let (mut editor, float) = editor_with_float();
    assert_eq!(editor.window().buffer(), editor.buffer_float().unwrap());
    // `line 1\n` starts at 7.
    assert_eq!(click(&mut editor, 1, 2), 9);
    assert!(drag(&mut editor, 2, 4));
    let selections = &editor.window_by_id(float).unwrap().selections;
    assert_eq!(selections.primary().mark, Some(9));
    assert_eq!(selections.primary().cursor, 18);
    assert!(selections.mark_active().is_active());
}

#[test]
fn a_hidden_buffer_float_takes_no_click() {
    use crate::minibuffer::Kind;
    let (mut editor, float) = editor_with_float();
    editor
        .open_prompt("Ask: ", Kind::Text { history: None })
        .unwrap();
    assert!(!editor.click_point(float, inside(1), 1));
    assert!(!editor.drag_point(float, inside(1), 1));
    assert_eq!(cursor(&editor, float), 0);
}

#[test]
fn a_drag_s_region_in_the_buffer_float_is_drawn_in_its_text_area() {
    let (mut editor, float) = editor_with_float();
    let mut screen = Screen::default();
    let mut region = Vec::new();
    editor.buffer_float_screen(&mut screen);
    editor.region_cells(float, &screen, &mut region);
    assert!(region.is_empty(), "no region before a drag");
    click(&mut editor, 1, 2);
    assert!(drag(&mut editor, 2, 4));
    editor.buffer_float_screen(&mut screen);
    editor.region_cells(float, &screen, &mut region);
    let text = editor.buffer_float_layout().unwrap().inner;
    assert!(!region.is_empty(), "the region shows");
    for cells in &region {
        assert!(cells.row >= text.row && cells.row + cells.rows <= text.row + text.rows);
        assert!(cells.column >= text.column);
    }
    // Hidden under a prompt, it has none.
    editor
        .open_prompt("Ask: ", crate::minibuffer::Kind::Text { history: None })
        .unwrap();
    editor.buffer_float_screen(&mut screen);
    editor.region_cells(float, &screen, &mut region);
    assert!(region.is_empty());
}
