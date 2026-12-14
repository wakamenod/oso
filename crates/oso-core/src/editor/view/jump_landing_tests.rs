//! Tests of how the view follows a jump to a place (ADR 0317): a place in view stays where it
//! is, one out of view or in a buffer newly shown lands in the middle row, as far as the first
//! row lets it, by view rows where lines wrap and by pixels where blocks stand among them.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::display_map::Block;
use crate::editor::Editor;
use crate::editor::edit_tests::editor_with;
use crate::editor::wrap_tests::settle;
use crate::frame::PixelGrid;
use crate::selection::SelectionSet;
use crate::window::ViewSize;

/// 100 lines, `line 0` to `line 99`, in a window of 10 rows.
fn hundred_lines() -> Editor {
    let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let (mut editor, _) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 40));
    editor
}

/// Moves the primary cursor alone to the start of `line`, from 0, and follows as a jump.
fn jump_to_line(editor: &mut Editor, line: usize, fresh: bool) -> bool {
    let offset = editor.current().1.text().line_start(line);
    editor.current_mut().0.selections = SelectionSet::new(offset);
    editor.follow_jump(fresh)
}

fn cursor_row(editor: &Editor) -> usize {
    let (window, buffer) = editor.current();
    window.cursor_row(&buffer.display())
}

#[test]
fn a_place_in_view_does_not_scroll() {
    let mut editor = hundred_lines();
    assert!(!jump_to_line(&mut editor, 9, false));
    assert_eq!(editor.top_row(), 0, "the last row in view");
    assert!(jump_to_line(&mut editor, 40, false));
    assert!(!jump_to_line(&mut editor, 36, false));
    assert_eq!(editor.top_row(), 35, "the first row in view");
}

#[test]
fn a_place_out_of_view_lands_in_the_middle_row_above_or_below() {
    let mut editor = hundred_lines();
    assert!(jump_to_line(&mut editor, 50, false));
    assert_eq!(editor.top_row(), 45, "not at the bottom edge");
    assert!(jump_to_line(&mut editor, 20, false));
    assert_eq!(editor.top_row(), 15, "not at the top edge");
    // Just past the bottom too: a jump is not a step down.
    assert!(jump_to_line(&mut editor, 25, false));
    assert_eq!(editor.top_row(), 20);
    // Near the start, the view stops at the first row.
    assert!(jump_to_line(&mut editor, 70, false));
    assert!(jump_to_line(&mut editor, 2, false));
    assert_eq!(editor.top_row(), 0);
}

#[test]
fn a_place_in_a_buffer_newly_shown_lands_in_the_middle_row_though_in_view() {
    let mut editor = hundred_lines();
    assert!(jump_to_line(&mut editor, 8, true));
    assert_eq!(editor.top_row(), 3);
    // Line 3 shows, on the top row, yet goes to the middle as far as the first row lets it.
    assert!(jump_to_line(&mut editor, 3, true));
    assert_eq!(editor.top_row(), 0);
    assert!(
        !jump_to_line(&mut editor, 2, true),
        "the top stops at the first row"
    );
}

#[test]
fn a_cursor_followed_only_sideways_is_not_centered() {
    let long = "x".repeat(200);
    let text: String = (0..40).map(|line| format!("{line} {long}\n")).collect();
    let (mut editor, _) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 40));
    jump_to_line(&mut editor, 30, false);
    assert_eq!(editor.top_row(), 25);
    // The end of a line in view, far right: the view goes right, and stays on its rows.
    let end = editor.current().1.text().line_end(27);
    editor.current_mut().0.selections = SelectionSet::new(end);
    assert!(editor.follow_jump(false));
    assert!(editor.window().scroll().left > 0);
    assert_eq!(editor.top_row(), 25);
}

#[test]
fn a_place_out_of_view_where_lines_wrap_lands_in_the_middle_view_row() {
    // Each line takes 2 view rows at 20 columns.
    let text: String = (0..60)
        .map(|line| format!("{line:02} {}\n", "word ".repeat(6)))
        .collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 20));
    assert!(editor.set_wraps(id, true));
    settle(&mut editor);
    assert!(jump_to_line(&mut editor, 40, false));
    let row = cursor_row(&editor);
    assert_eq!(row, 80, "two view rows a line");
    assert_eq!(editor.top_row(), row - 5);
    // A place in view stays.
    assert!(!jump_to_line(&mut editor, 42, false));
    assert_eq!(editor.top_row(), row - 5);
}

#[test]
fn a_place_out_of_view_past_a_block_lands_in_the_middle_by_pixels() {
    let text: String = (0..40).map(|line| format!("l{line}\n")).collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(10, 20));
    editor.set_pixel_grid(PixelGrid::new(8.0, 10.0));
    let block = Block {
        line: 1,
        height: 30,
        key: 1,
    };
    editor.set_blocks(id, 0..41, &[block]);
    editor.follow_cursor();
    assert!(jump_to_line(&mut editor, 30, false));
    // Below the block, a view row is a line's, one past its own: l30 is row 31.
    let row = cursor_row(&editor);
    assert_eq!(row, 31);
    assert_eq!((editor.top_row(), editor.window().vscroll()), (row - 5, 0));
    assert!(!jump_to_line(&mut editor, 28, false), "in view");
}
