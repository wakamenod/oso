//! Tests of scrolling a window whose rows have blocks among them by pixels (ADR 0246, PR 3):
//! `C-v` and `M-v`, lines, the wheel, `C-l` and following the cursor into a block taller than
//! the window, a click there, an edit before the top and a resize. A block's row is as tall as
//! the block, in physical pixels.
//!
//! Must not depend on: `command` or `keymap`; these run on the editor alone.

use crate::buffer::BufferId;
use crate::display_map::Block;
use crate::editor::Editor;
use crate::editor::edit_tests::{editor_with, self_insert};
use crate::frame::PixelGrid;
use crate::motion::Edge;
use crate::selection::SelectionSet;
use crate::window::{Recenter, Screen, ViewSize};

/// Ten lines, `l0` to `l9`, 3 bytes each, and a block `height` px tall below `l1`, in a window
/// of 3 rows; rows of text are 10 px. With 42: y 0 `l0` 0–10, 1 `l1` 10–20, 2 the block 20–62,
/// 3 `l2` 62–72, 4 `l3` 72–82, … 11 the empty line.
fn editor(height: u32) -> (Editor, BufferId) {
    let text: String = (0..10).map(|line| format!("l{line}\n")).collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(3, 20));
    editor.set_pixel_grid(PixelGrid::new(8.0, 10.0));
    let block = Block {
        line: 1,
        height,
        key: 1,
    };
    editor.set_blocks(id, 0..11, &[block]);
    editor.follow_cursor();
    (editor, id)
}

/// The selected window's top row, its `vscroll` and its primary cursor.
fn view(editor: &Editor) -> (usize, u32, usize) {
    let window = editor.window();
    (
        editor.top_row(),
        window.vscroll(),
        window.selections.primary().cursor,
    )
}

fn at(editor: &mut Editor, offset: usize) {
    editor.current_mut().0.selections = SelectionSet::new(offset);
}

#[test]
fn screens_page_through_a_tall_block_and_the_cursor_stays_on_its_line() {
    let (mut editor, _) = editor(42);
    assert_eq!(editor.scroll_screen(false), Err(Edge::Start));
    // A page is 30 px less two rows of 10. l0 left behind goes to l1.
    assert_eq!(editor.scroll_screen(true), Ok(true));
    assert_eq!(view(&editor), (1, 0, 3));
    assert_eq!(editor.scroll_screen(true), Ok(true));
    assert_eq!(view(&editor), (1, 10, 3), "into l1's block; on l1 still");
    for _ in 0..4 {
        let _ = editor.scroll_screen(true);
    }
    assert_eq!(view(&editor), (1, 50, 3));
    // Past it, whole: the cursor goes to the top's row, l3.
    assert_eq!(editor.scroll_screen(true), Ok(true));
    assert_eq!(view(&editor), (4, 0, 9));
    assert_eq!(editor.scroll_screen(false), Ok(true));
    assert_eq!(view(&editor), (3, 0, 9));
    assert_eq!(editor.scroll_screen(false), Ok(true));
    assert_eq!(view(&editor), (1, 42, 9), "back into it, l3 at the bottom");
    editor.follow_cursor();
    assert_eq!(view(&editor), (1, 42, 9), "nothing to follow");
}

#[test]
fn lines_the_wheel_and_recentering_go_into_a_tall_block() {
    let (mut editor, _) = editor(42);
    let id = editor.window().id();
    assert!(editor.scroll_view(id, 2));
    assert_eq!(view(&editor), (1, 10, 3));
    // From 20 px, the block's top: a row on, past it to l2, and back.
    assert_eq!(editor.scroll_lines(1), Ok(true));
    assert_eq!(view(&editor), (3, 0, 6));
    assert_eq!(editor.scroll_lines(-1), Ok(true));
    assert_eq!(view(&editor), (1, 10, 3));
    assert!(editor.scroll_view(id, -9));
    assert_eq!(view(&editor), (0, 0, 3));
    at(&mut editor, 6);
    assert!(editor.recenter(Recenter::Middle));
    assert_eq!(view(&editor), (1, 42, 6), "l2 a row below the top");
    assert!(editor.recenter(Recenter::Line(-1)));
    assert_eq!(view(&editor), (1, 32, 6));
}

#[test]
fn the_view_follows_the_cursor_into_a_tall_block_by_the_fewest_pixels() {
    let (mut editor, _) = editor(42);
    at(&mut editor, 6);
    assert!(editor.follow_cursor());
    assert_eq!(view(&editor), (1, 32, 6), "l2 at the bottom");
    at(&mut editor, 3);
    assert!(!editor.follow_cursor(), "l1 counts as in view");
    at(&mut editor, 0);
    assert!(editor.follow_cursor());
    assert_eq!(view(&editor), (0, 0, 0));
}

#[test]
fn a_click_finds_its_row_below_the_windows_top_with_a_vscroll() {
    let (mut editor, _) = editor(42);
    let id = editor.window().id();
    editor.scroll_view(id, 5);
    assert_eq!(view(&editor), (1, 40, 3));
    let mut screen = Screen::default();
    editor.screen_of(id, &mut screen);
    // From 50 px: the block, 30 px of it above, l2 at 12 px.
    assert_eq!((screen.top(), screen.vscroll()), (2, 30));
    // In the second cell, 8 px wide.
    assert!(editor.click_point(id, 14, 8));
    assert_eq!(view(&editor), (1, 40, 7), "on l2");
    assert!(editor.click_point(id, 0, 8));
    assert_eq!(view(&editor), (1, 40, 5), "the block's row: its line's end");
}

#[test]
fn an_edit_before_the_top_keeps_its_vscroll_and_a_taller_window_drops_it() {
    let (mut editor, _) = editor(42);
    let id = editor.window().id();
    editor.scroll_view(id, 5);
    at(&mut editor, 0);
    self_insert(&mut editor, "x");
    let window = editor.window();
    assert_eq!((window.scroll().start, window.vscroll()), (4, 40));
    // At 8 rows, 80 px, l1's unit fits.
    editor.set_view_size(ViewSize::new(8, 20));
    assert_eq!(editor.window().vscroll(), 0);
}

#[test]
fn the_other_window_pages_by_its_own_pixels() {
    let (mut editor, _) = editor(42);
    editor.set_view_size(ViewSize::new(3, 80));
    let first = editor.window().id();
    let other = editor
        .split_window(crate::frame::Way::Across, true)
        .expect("room for two");
    assert_eq!(editor.scroll_screen_of(first, true), Ok(true));
    assert_eq!(editor.scroll_screen_of(first, true), Ok(true));
    let window = editor.window_by_id(first).unwrap();
    assert_eq!((window.vscroll(), editor.window().id()), (10, other));
}

#[test]
fn a_block_of_whole_rows_is_paged_into_by_base_rows() {
    let (mut editor, _) = editor(60);
    // A page is a row of text.
    let _ = editor.scroll_screen(true);
    let _ = editor.scroll_screen(true);
    assert_eq!(view(&editor), (1, 10, 3));
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    // The screen starts at the block's top.
    assert_eq!((screen.top(), screen.vscroll()), (2, 0));
    assert!(screen.rows()[0].block.is_some());
}
