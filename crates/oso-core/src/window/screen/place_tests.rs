//! Tests of where a screen's rows are in pixels (ADR 0246): tops and heights by the kind of row,
//! wrapped or not, with a preedit's line laid out again, from a top past a block, and the row a
//! pixel is in. A block's row is as tall as the block, in physical pixels.
//!
//! Must not depend on: `editor` or `command`; windows are made here.

use super::block_tests::make;
use super::*;
use crate::display_map::Preedit;
use crate::window::Scroll;
use proptest::prelude::*;

/// Rows of text 10 pixels tall.
const BASE: u32 = 10;

fn heights() -> RowHeights {
    RowHeights::new(BASE)
}

fn screen(window: &Window, display: &DisplaySnapshot, preedit: Option<&Preedit>) -> Screen {
    let mut out = Screen::default();
    window.screen_into((display, preedit), heights(), &mut out);
    out
}

/// Each row's (top, height).
fn places(screen: &Screen) -> Vec<(u32, u32)> {
    let rows = screen.rows().iter();
    rows.map(|row| (row.top, row.height)).collect()
}

#[test]
fn rows_of_one_height_are_placed_a_height_apart() {
    let (window, display) = make("ab\ncd\nef", &[], (6, 10), false, 0);
    let mut out = Screen::default();
    window.screen_into((&display, None), RowHeights::new(18), &mut out);
    assert_eq!(places(&out), [(0, 18), (18, 18), (36, 18)]);
}

#[test]
fn a_blocks_row_takes_its_own_height_unwrapped_and_wrapped() {
    for wraps in [false, true] {
        let (window, display) = make("ab\ncd\nef", &[(1, 6)], (6, 10), wraps, 0);
        let shown = screen(&window, &display, None);
        assert_eq!(
            places(&shown),
            [(0, 10), (10, 10), (20, 6), (26, 10)],
            "wraps: {wraps}"
        );
    }
}

#[test]
fn a_wrapped_lines_rows_and_its_block_go_on_from_each_other() {
    // Twenty letters wrap at 10 columns into three rows, 9 cells and the mark each.
    let (window, display) = make("abcdefghijklmnopqrst\nx", &[(0, 3)], (6, 10), true, 0);
    let shown = screen(&window, &display, None);
    assert_eq!(
        places(&shown),
        [(0, 10), (10, 10), (20, 10), (30, 3), (33, 10)]
    );
}

#[test]
fn a_top_past_a_block_starts_at_zero() {
    let (mut window, display) = make("ab\ncd\nef\ngh", &[(0, 6)], (6, 10), false, 0);
    window.set_scroll(Scroll { start: 3, left: 0 });
    let shown = screen(&window, &display, None);
    assert_eq!(places(&shown), [(0, 10), (10, 10), (20, 10)]);
}

#[test]
fn a_preedits_line_laid_out_again_keeps_the_rows_after_it_in_place() {
    // The preedit wraps the first line over a second row; the block below it follows that row.
    let (window, display) = make("abcdefgh\ncd", &[(0, 3)], (6, 10), true, 8);
    let preedit = Preedit::new("xyz".into(), None);
    let shown = screen(&window, &display, Some(&preedit));
    assert_eq!(places(&shown), [(0, 10), (10, 10), (20, 3), (23, 10)]);
}

#[test]
fn a_pixel_is_in_the_row_whose_top_it_is_at_or_below() {
    let (window, display) = make("ab\ncd\nef", &[(1, 6)], (6, 10), false, 0);
    let shown = screen(&window, &display, None);
    let at = |y| shown.row_at(y);
    assert_eq!(
        (at(0), at(9), at(10), at(19)),
        (Some(0), Some(0), Some(1), Some(1))
    );
    assert_eq!((at(20), at(25)), (Some(2), Some(2)), "the block's");
    assert_eq!((at(26), at(35)), (Some(3), Some(3)));
    assert_eq!(
        (at(36), at(u32::MAX)),
        (None, None),
        "past the last row's bottom"
    );
    assert_eq!(Screen::default().row_at(0), None, "no rows");
}

#[test]
fn a_span_of_rows_is_from_the_firsts_top_to_the_lasts_bottom() {
    // l0 0–10, l1 10–20, its block's row 20–26, l2 26–36.
    let (window, display) = make("ab\ncd\nef", &[(1, 6)], (6, 10), false, 0);
    let shown = screen(&window, &display, None);
    assert_eq!(shown.span_px(0..1), Some((0, 10)));
    assert_eq!(shown.span_px(1..3), Some((10, 16)), "a row and its block");
    assert_eq!(shown.span_px(3..4), Some((26, 10)));
    // Past the last row, rows of text below it, as the frame's cells under it are.
    assert_eq!(shown.span_px(4..5), Some((36, 10)));
    assert_eq!(shown.span_px(3..6), Some((26, 30)));
    assert_eq!(shown.span_px(2..2), None, "no rows");
    assert_eq!(Screen::default().span_px(0..1), Some((0, 1)), "none placed");
}

proptest! {
    /// Whatever the text, the blocks, the wrap, the top and a preedit, each row's top is the
    /// heights of the rows before it, its height a row of text's or its block's, and its pixels
    /// are its own.
    #[test]
    fn prop_rows_are_placed_by_their_heights(
        text in "[ab\n]{0,60}",
        blocks in proptest::collection::vec((0usize..12, 1u32..40), 0..4),
        (top, cursor) in (0usize..60, 0usize..60),
        rows in 1usize..10,
        wraps in proptest::bool::ANY,
        composed in proptest::option::of("[xy]{1,6}"),
    ) {
        let cursor = cursor.min(text.len());
        let (mut window, display) = make(&text, &blocks, (rows, 10), wraps, cursor);
        window.set_scroll(Scroll { start: top.min(text.len()), left: 0 });
        let preedit = composed.map(|composed| Preedit::new(composed, None));
        let shown = screen(&window, &display, preedit.as_ref());
        let mut bottom = 0;
        for (index, row) in shown.rows().iter().enumerate() {
            let height = match row.block {
                Some(_) => (display.block_below(row.line, row.end))
                    .map_or(0, |block| u32::from(block.height)),
                None => BASE,
            };
            prop_assert_eq!((row.top, row.height), (bottom, height));
            prop_assert_eq!(shown.row_at(row.top), Some(index));
            prop_assert_eq!(shown.row_at(row.top + height - 1), Some(index));
            prop_assert_eq!(shown.span_px(index..index + 1), Some((i64::from(bottom), height)));
            let whole = shown.span_px(0..index + 1);
            prop_assert_eq!(whole, Some((0, bottom + height)));
            bottom += height;
        }
        prop_assert_eq!(shown.row_at(bottom), None);
    }
}
