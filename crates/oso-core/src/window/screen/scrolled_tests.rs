//! Tests of a screen from a `vscroll` into a unit taller than the window (ADR 0246, PR 3): its
//! first row, perhaps a block's, in part above the window's top, its rows counted by pixels, the
//! row a pixel is in, and the cursor's place. Blocks' rows are weighed apart from rows of text,
//! as only tests do until blocks have heights of their own.
//!
//! Must not depend on: `editor` or `command`; windows are made here.

use super::block_tests::make;
use super::*;
use crate::display_map::Preedit;
use crate::window::{PxRows, ScreenBlock, TopPx};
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

/// Each row's (top, height), and which of its block's rows it is.
fn places(screen: &Screen) -> Vec<(u32, u32, Option<u32>)> {
    let rows = screen.rows().iter();
    rows.map(|row| (row.top, row.height, row.block.map(|block| block.row)))
        .collect()
}

/// Four lines, six rows of a block below `l1`, in a window of 3 rows, 30 px: y 0 `l0` 0–10,
/// 1 `l1` 10–20, 2–7 the block 20–62, 8 `l2` 62–72, 9 `l3` 72–82, 10 the empty line.
fn sample(wraps: bool, cursor: usize, vscroll: u32) -> (Window, DisplaySnapshot) {
    let (mut window, display) = make("l0\nl1\nl2\nl3\n", &[(1, 6)], (3, 10), wraps, cursor);
    let at = TopPx { row: 1, vscroll };
    window.set_view_px(at, &display);
    (window, display)
}

#[test]
fn a_screen_into_a_block_starts_at_its_first_row_in_view() {
    for wraps in [false, true] {
        let (window, display) = sample(wraps, 0, 20);
        let shown = screen(&window, &display, None);
        // From 30 px: the block's second row, 3 px of it above; through its sixth.
        assert_eq!((shown.top(), shown.vscroll()), (3, 3), "wraps {wraps}");
        // Counted from the window's top: the first row 3 px above it.
        assert_eq!(shown.span_px(0..2), Some((-3, 14)), "wraps {wraps}");
        assert_eq!(
            places(&shown),
            [
                (0, 7, Some(1)),
                (7, 7, Some(2)),
                (14, 7, Some(3)),
                (21, 7, Some(4)),
                (28, 7, Some(5)),
            ],
            "wraps {wraps}"
        );
        let block = shown.rows()[0].block;
        assert_eq!(
            block,
            Some(ScreenBlock {
                key: 10,
                row: 1,
                rows: 6
            })
        );
        // The window's pixel 0 is the first row's 3rd; its pixel 4, the second row's first.
        let at = |y| shown.row_at(y);
        assert_eq!(
            (at(0), at(3), at(4), at(31)),
            (Some(0), Some(0), Some(1), Some(4))
        );
        assert_eq!(at(32), None, "below the last row");
    }
}

#[test]
fn a_vscroll_inside_a_row_of_text_keeps_that_row_first() {
    let (window, display) = sample(false, 0, 5);
    let shown = screen(&window, &display, None);
    assert_eq!((shown.top(), shown.vscroll()), (1, 5));
    assert_eq!(
        places(&shown),
        [
            (0, 10, None),
            (10, 7, Some(0)),
            (17, 7, Some(1)),
            (24, 7, Some(2)),
            (31, 7, Some(3)),
        ]
    );
}

#[test]
fn rows_after_the_unit_show_below_it_and_the_cursor_is_placed_among_them() {
    // `l2` starts at 6.
    let (window, display) = sample(false, 6, 45);
    let shown = screen(&window, &display, None);
    // From 55 px: the block's last row, l2 and l3 whole, the empty line in part.
    assert_eq!((shown.top(), shown.vscroll()), (7, 0));
    assert_eq!(
        places(&shown),
        [
            (0, 7, Some(5)),
            (7, 10, None),
            (17, 10, None),
            (27, 10, None)
        ]
    );
    let place = window.cursor_place((&display, heights()), None);
    assert_eq!(place.map(|place| place.0), Some(1), "l2, the second row");
    assert_eq!(
        shown.span_px(1..2),
        Some((7, 10)),
        "below the block's last row"
    );
    // On l1, scrolled past: not drawn.
    let (window, display) = sample(false, 3, 45);
    assert_eq!(window.cursor_place((&display, heights()), None), None);
}

#[test]
fn a_preedits_rows_count_by_pixels_too() {
    // The preedit wraps l2 over a second row, which pushes l3 down.
    let (mut window, display) = make("l0\nl1\nl2\nl3\n", &[(1, 6)], (3, 5), true, 8);
    window.set_view_px(
        TopPx {
            row: 1,
            vscroll: 45,
        },
        &display,
    );
    let preedit = Preedit::new("xyz".into(), None);
    let shown = screen(&window, &display, Some(&preedit));
    assert_eq!(
        places(&shown),
        [
            (0, 7, Some(5)),
            (7, 10, None),
            (17, 10, None),
            (27, 10, None)
        ]
    );
    let place = window.cursor_place((&display, heights()), Some(&preedit));
    assert_eq!(
        place.map(|place| place.0),
        Some(1),
        "where the preedit starts: l2's first row"
    );
}

proptest! {
    /// From any top, a screen's rows cover the window's pixels from its first row's `vscroll`
    /// on, or run to the buffer's end, and are those the window's rows say show.
    #[test]
    fn prop_a_screen_covers_the_window(
        lines in 1usize..20,
        blocks in prop::collection::vec((0usize..20, 1u32..12), 0..4),
        (base, block) in (1u32..12, 1u32..16),
        size in 1usize..8,
        wraps in any::<bool>(),
        (row, vscroll) in (0usize..60, 0u32..400),
    ) {
        let text: String = (0..lines).map(|line| format!("l{line}\n")).collect();
        let (mut window, display) = make(&text, &blocks, (size, 10), wraps, 0);
        let heights = RowHeights::new(base).with_block_row(block);
        let at = {
            let rows = window.rows(&display);
            let row = rows.text_row(row.min(rows.count() - 1), false);
            PxRows::new(rows, heights, size).valid(TopPx { row, vscroll })
        };
        window.set_view_px(at, &display);
        let rows = window.rows(&display);
        let px = PxRows::new(rows, heights, size);
        let mut shown = Screen::default();
        window.screen_into((&display, None), heights, &mut shown);
        let (first, above, count) = px.shown(at);
        prop_assert_eq!((shown.top(), shown.vscroll(), shown.rows().len()), (first, above, count));
        let first_row = shown.rows()[0];
        prop_assert!(shown.vscroll() < first_row.height);
        let last = shown.rows()[count - 1];
        let bottom = (last.top + last.height) as usize;
        let window_px = size * base as usize;
        prop_assert!(
            bottom >= window_px + shown.vscroll() as usize || first + count == rows.count(),
            "covers the window or runs to the end"
        );
        prop_assert!((last.top as usize) < window_px + shown.vscroll() as usize);
    }
}
