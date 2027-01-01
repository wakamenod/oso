//! Tests of a screen from a `vscroll` into a unit taller than the window (ADR 0246, PR 3): its
//! first row, perhaps a block's, in part above the window's top, its rows counted by pixels, the
//! row a pixel is in, and the cursor's place. A block's row is as tall as the block.
//!
//! Must not depend on: `editor` or `command`; windows are made here.

use super::block_tests::make;
use super::*;
use crate::display_map::Preedit;
use crate::window::{PxRows, ScreenBlock, TopPx};
use proptest::prelude::*;

/// Rows of text 10 pixels tall.
fn heights() -> RowHeights {
    RowHeights::new(10)
}

fn screen(window: &Window, display: &DisplaySnapshot, preedit: Option<&Preedit>) -> Screen {
    let mut out = Screen::default();
    window.screen_into((display, preedit), heights(), &mut out);
    out
}

/// Each row's (top, height), and whether it is a block's.
fn places(screen: &Screen) -> Vec<(u32, u32, bool)> {
    let rows = screen.rows().iter();
    rows.map(|row| (row.top, row.height, row.block.is_some()))
        .collect()
}

/// Four lines, a block 42 px tall below `l1`, in a window of 3 rows, 30 px: y 0 `l0` 0–10,
/// 1 `l1` 10–20, 2 the block 20–62, 3 `l2` 62–72, 4 `l3` 72–82, 5 the empty line 82–92.
fn sample(wraps: bool, cursor: usize, vscroll: u32) -> (Window, DisplaySnapshot) {
    let (mut window, display) = make("l0\nl1\nl2\nl3\n", &[(1, 42)], (3, 10), wraps, cursor);
    let at = TopPx { row: 1, vscroll };
    window.set_view_px(at, &display);
    (window, display)
}

#[test]
fn a_screen_into_a_block_starts_at_its_row() {
    for wraps in [false, true] {
        let (window, display) = sample(wraps, 0, 20);
        let shown = screen(&window, &display, None);
        // From 30 px: the block's row, 10 px of it above, through the window's bottom.
        assert_eq!((shown.top(), shown.vscroll()), (2, 10), "wraps {wraps}");
        // Counted from the window's top: the row 10 px above it.
        assert_eq!(shown.span_px(0..1), Some((-10, 42)), "wraps {wraps}");
        assert_eq!(places(&shown), [(0, 42, true)], "wraps {wraps}");
        assert_eq!(
            shown.rows()[0].block,
            Some(ScreenBlock {
                key: 10,
                of_field: false
            })
        );
        assert_eq!(shown.in_view(3).len(), 1, "one row in three rows' pixels");
        // The window's pixel 0 is the block's 10th; its pixel 31, the block's last.
        let at = |y| shown.row_at(y);
        assert_eq!((at(0), at(31)), (Some(0), Some(0)));
        assert_eq!(at(32), None, "below the last row");
    }
}

#[test]
fn a_vscroll_inside_a_row_of_text_keeps_that_row_first() {
    let (window, display) = sample(false, 0, 5);
    let shown = screen(&window, &display, None);
    assert_eq!((shown.top(), shown.vscroll()), (1, 5));
    assert_eq!(places(&shown), [(0, 10, false), (10, 42, true)]);
}

#[test]
fn rows_after_the_unit_show_below_it_and_the_cursor_is_placed_among_them() {
    // `l2` starts at 6.
    let (window, display) = sample(false, 6, 45);
    let shown = screen(&window, &display, None);
    // From 55 px: the block's last 7 px, l2 and l3 whole, the empty line in part.
    assert_eq!((shown.top(), shown.vscroll()), (2, 35));
    assert_eq!(
        places(&shown),
        [
            (0, 42, true),
            (42, 10, false),
            (52, 10, false),
            (62, 10, false)
        ]
    );
    assert_eq!(shown.in_view(3).len(), 4, "four rows in three rows' pixels");
    let place = window.cursor_place((&display, heights()), None);
    assert_eq!(place.map(|place| place.0), Some(1), "l2, the second row");
    assert_eq!(shown.span_px(1..2), Some((7, 10)), "below the block");
    // On l1, scrolled past: not drawn.
    let (window, display) = sample(false, 3, 45);
    assert_eq!(window.cursor_place((&display, heights()), None), None);
}

#[test]
fn a_preedits_rows_count_by_pixels_too() {
    // The preedit wraps l2 over a second row, which pushes l3 down.
    let (mut window, display) = make("l0\nl1\nl2\nl3\n", &[(1, 42)], (3, 5), true, 8);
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
            (0, 42, true),
            (42, 10, false),
            (52, 10, false),
            (62, 10, false)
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
        blocks in prop::collection::vec((0usize..20, 1u32..120), 0..4),
        base in 1u32..12,
        size in 1usize..8,
        wraps in any::<bool>(),
        (row, vscroll) in (0usize..60, 0u32..400),
    ) {
        let text: String = (0..lines).map(|line| format!("l{line}\n")).collect();
        let (mut window, display) = make(&text, &blocks, (size, 10), wraps, 0);
        let heights = RowHeights::new(base);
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
