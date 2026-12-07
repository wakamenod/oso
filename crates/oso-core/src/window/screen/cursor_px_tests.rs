//! Tests of where the cursor's row is in pixels without a screen (ADR 0246, PR 4): the place the
//! input method and the floats at point take, which must be where the screen draws the row,
//! after blocks, under a `vscroll` and with a preedit. Blocks' rows are weighed apart from rows
//! of text, as only tests do until blocks have heights of their own.
//!
//! Must not depend on: `editor` or `command`; windows are made here.

use super::block_tests::make;
use super::*;
use crate::display_map::Preedit;
use crate::window::{PxRows, TopPx};
use proptest::prelude::*;

/// Rows of text 10 pixels tall, a block's 7.
fn heights() -> RowHeights {
    RowHeights::new(10).with_block_row(7)
}

fn screen(window: &Window, display: &DisplaySnapshot, preedit: Option<&Preedit>) -> Screen {
    let mut out = Screen::default();
    window.screen_into((display, preedit), heights(), &mut out);
    out
}

/// The cursor's row's (index, top, height).
fn px(
    window: &Window,
    display: &DisplaySnapshot,
    preedit: Option<&Preedit>,
) -> Option<(usize, i64, u32)> {
    let place = window.cursor_px((display, heights()), preedit);
    place.map(|place| (place.row, place.top, place.height))
}

#[test]
fn rows_of_one_height_place_the_cursor_a_height_a_row() {
    let (window, display) = make("ab\ncd\nef", &[], (6, 10), false, "ab\ncd\n".len());
    let place = window.cursor_px((&display, RowHeights::new(18)), None);
    assert_eq!(
        place.map(|place| (place.row, place.top, place.height)),
        Some((2, 36, 18))
    );
}

#[test]
fn a_cursor_below_a_block_is_below_its_pixels() {
    for wraps in [false, true] {
        // l0 0–10, l1 10–20, its block's two rows 20–34, l2 34–44.
        let (window, display) = make("l0\nl1\nl2", &[(1, 2)], (6, 10), wraps, "l0\nl1\n".len());
        assert_eq!(
            px(&window, &display, None),
            Some((4, 34, 10)),
            "wraps {wraps}"
        );
    }
}

#[test]
fn a_cursor_under_a_vscroll_is_at_its_rows_top_less_it() {
    // Six rows of a block below l1, 20–62 px, in a window of three rows; from 55 px: the
    // block's last row, then l2 7 px down.
    let (mut window, display) = make("l0\nl1\nl2\nl3\n", &[(1, 6)], (3, 10), false, 6);
    window.set_view_px(
        TopPx {
            row: 1,
            vscroll: 45,
        },
        &display,
    );
    assert_eq!(px(&window, &display, None), Some((1, 7, 10)));
    // l1's row, 5 px of it in view above the block: cut by the window's top.
    let (mut window, display) = make("l0\nl1\nl2\nl3\n", &[(1, 6)], (3, 10), false, 3);
    window.set_view_px(TopPx { row: 1, vscroll: 5 }, &display);
    assert_eq!(px(&window, &display, None), Some((0, -5, 10)));
}

#[test]
fn a_cursor_on_a_preedits_second_row_is_below_its_first() {
    // The preedit wraps l1 over a second row after the block below l0.
    let (window, display) = make(
        "l0\nabcdefgh\nl2",
        &[(0, 1)],
        (6, 10),
        true,
        "l0\nabcdefgh".len(),
    );
    let preedit = Preedit::new("xyz".into(), None);
    let shown = screen(&window, &display, Some(&preedit));
    let place = px(&window, &display, Some(&preedit));
    let (row, top, height) = place.expect("in view");
    assert_eq!(shown.span_px(row..row + 1), Some((top, height)));
}

proptest! {
    /// Whatever the text, the blocks, the heights, the wrap, the top, the `vscroll` and a
    /// preedit, the cursor's row's pixels are those its screen places it at, and that row is a
    /// row of text.
    #[test]
    fn prop_the_cursors_pixels_are_its_screen_rows(
        lines in 1usize..14,
        long in any::<bool>(),
        blocks in prop::collection::vec((0usize..14, 1u32..8), 0..4),
        (base, block) in (1u32..12, 1u32..16),
        size in 1usize..7,
        wraps in any::<bool>(),
        (row, vscroll) in (0usize..60, 0u32..300),
        at in 0usize..400,
        composed in proptest::option::of("[xy]{1,12}"),
    ) {
        let text: String = (0..lines)
            .map(|line| if long { format!("l{line} abcdefghijklm\n") } else { format!("l{line}\n") })
            .collect();
        let cursor = at.min(text.len());
        let (mut window, display) = make(&text, &blocks, (size, 10), wraps, cursor);
        let heights = RowHeights::new(base).with_block_row(block);
        let at = {
            let rows = window.rows(&display);
            let row = rows.text_row(row.min(rows.count() - 1), false);
            PxRows::new(rows, heights, size).valid(TopPx { row, vscroll })
        };
        window.set_view_px(at, &display);
        let preedit = composed.map(|composed| Preedit::new(composed, None));
        let mut shown = Screen::default();
        window.screen_into((&display, preedit.as_ref()), heights, &mut shown);
        let place = window.cursor_px((&display, heights), preedit.as_ref());
        if let Some(place) = place {
            let index = place.row;
            prop_assert_eq!(shown.span_px(index..index + 1), Some((place.top, place.height)));
            prop_assert!(shown.rows()[index].block.is_none(), "a row of text");
        }
        if preedit.is_none() {
            // Without a preedit, the row the screen shows the cursor on, if it shows it.
            let point = display.offset_to_display_point(cursor);
            prop_assert_eq!(place.map(|place| place.row), shown.row_of(point));
        }
    }
}
