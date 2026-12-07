//! Tests of scrolling a window whose rows have blocks among them by pixels (ADR 0246, PR 3):
//! `C-v` and `M-v`, lines, the wheel, `C-l` and following the cursor into a block taller than
//! the window, a click there, an edit before the top and a resize. Blocks' rows are weighed
//! apart from rows of text, as only tests do until blocks have heights of their own, but in the
//! last test, which scrolls as the app does now.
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

/// Ten lines, `l0` to `l9`, 3 bytes each, and six rows of a block below `l1`, in a window of 3
/// rows; rows of text are 10 px and, if `block` says, a block's 7. With 7: y 0 `l0` 0–10, 1
/// `l1` 10–20, 2–7 the block 20–62, 8 `l2` 62–72, 9 `l3` 72–82, … 16 the empty line.
fn editor(block: Option<u32>) -> (Editor, BufferId) {
    let text: String = (0..10).map(|line| format!("l{line}\n")).collect();
    let (mut editor, id) = editor_with(&text);
    editor.set_view_size(ViewSize::new(3, 20));
    editor.set_pixel_grid(PixelGrid::new(8.0, 10.0));
    if let Some(block) = block {
        editor.weigh_block_rows(block);
    }
    let block = Block {
        line: 1,
        rows: 6,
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
    let (mut editor, _) = editor(Some(7));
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
    assert_eq!(view(&editor), (9, 0, 9));
    assert_eq!(editor.scroll_screen(false), Ok(true));
    assert_eq!(view(&editor), (8, 0, 9));
    assert_eq!(editor.scroll_screen(false), Ok(true));
    assert_eq!(view(&editor), (1, 42, 9), "back into it, l3 at the bottom");
    editor.follow_cursor();
    assert_eq!(view(&editor), (1, 42, 9), "nothing to follow");
}

#[test]
fn lines_the_wheel_and_recentering_go_into_a_tall_block() {
    let (mut editor, _) = editor(Some(7));
    let id = editor.window().id();
    assert!(editor.scroll_view(id, 2));
    assert_eq!(view(&editor), (1, 10, 3));
    // From 20 px, the block's first row: three rows on, its fourth, at 41 px.
    assert_eq!(editor.scroll_lines(3), Ok(true));
    assert_eq!(view(&editor), (1, 31, 3));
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
    let (mut editor, _) = editor(Some(7));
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
    let (mut editor, _) = editor(Some(7));
    let id = editor.window().id();
    editor.scroll_view(id, 5);
    assert_eq!(view(&editor), (1, 40, 3));
    let mut screen = Screen::default();
    editor.screen_of(id, &mut screen);
    // From 50 px: the block's fifth row, 2 px of it above, l2 at 12 px.
    assert_eq!((screen.top(), screen.vscroll()), (6, 2));
    assert!(editor.click_point(id, 14, 1));
    assert_eq!(view(&editor), (1, 40, 7), "on l2");
    assert!(editor.click_point(id, 0, 1));
    assert_eq!(view(&editor), (1, 40, 5), "a block's row: its line's end");
}

#[test]
fn an_edit_before_the_top_keeps_its_vscroll_and_a_taller_window_drops_it() {
    let (mut editor, _) = editor(Some(7));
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
    let (mut editor, _) = editor(Some(7));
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
fn a_block_of_whole_rows_is_paged_into_by_its_rows_as_the_app_does_now() {
    let (mut editor, _) = editor(None);
    // Each row 10 px: a page is a row.
    let _ = editor.scroll_screen(true);
    let _ = editor.scroll_screen(true);
    assert_eq!(view(&editor), (1, 10, 3));
    let mut screen = Screen::default();
    editor.screen(&mut screen);
    // The screen starts at the block's first row, whole.
    assert_eq!((screen.top(), screen.vscroll()), (2, 0));
    let block = screen.rows()[0].block.map(|block| block.row);
    assert_eq!(block, Some(0));
}
