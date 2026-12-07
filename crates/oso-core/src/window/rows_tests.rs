//! Tests of a window's rows in pixels (ADR 0246): through its wrap's height index, or of the
//! base height each with no wrap.
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use super::Rows;
use crate::display_map::wrap_map::{RowHeights, WrapMap};
use crate::display_map::{Block, DisplayMap, TabWidth};
use crate::rope::Rope;

#[test]
fn rows_with_no_wrap_are_their_index_times_the_base() {
    let rope = Rope::from("a\nb\nc");
    let display = DisplayMap::new(&rope, TabWidth::new(4)).snapshot();
    let rows = Rows::new(&display, None);
    let heights = RowHeights::new(18);
    assert_eq!(rows.px_count(heights), 3 * 18);
    assert_eq!(rows.top(2, heights), 36);
    assert_eq!(rows.top(9, heights), 54, "past the last, their bottom");
    assert_eq!(rows.at_px(37, heights), (2, 1));
    assert_eq!(
        rows.at_px(400, heights),
        (2, 17),
        "past the end, the last pixel"
    );
}

#[test]
fn rows_with_blocks_read_the_wraps_index() {
    let rope = Rope::from("ab\ncd\nef");
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    let block = Block {
        line: 1,
        height: 25,
        key: 0,
    };
    map.set_blocks(0..3, &[block]);
    let display = map.snapshot();
    let wrap = WrapMap::unwrapped(&display);
    let rows = Rows::new(&display, Some((&wrap, display.revision())));
    let heights = RowHeights::new(10);
    // y: 0 `ab` 0–10, 1 `cd` 10–20, 2 the block 20–45, 3 `ef` 45–55.
    assert_eq!(rows.count(), 4);
    assert_eq!(rows.px_count(heights), 55);
    for y in 0..4 {
        assert_eq!(rows.top(y, heights), wrap.snapshot().top_of(y, heights));
    }
    assert_eq!(rows.at_px(23, heights), (2, 3));
    assert_eq!(rows.at_px(44, heights), (2, 24), "the block's last pixel");
    assert_eq!(rows.at_px(45, heights), (3, 0));
}

#[test]
fn rows_of_text_past_a_row_count_the_blocks_between() {
    let rope = Rope::from("a\nb\nc\nd");
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    let block = |line| Block {
        line,
        height: 3,
        key: 0,
    };
    // No blocks: as many rows, at most the count.
    let display = map.snapshot();
    let wrap = WrapMap::unwrapped(&display);
    let rows = Rows::new(&display, Some((&wrap, display.revision())));
    assert_eq!(
        (rows.past_text_rows(1, 2), rows.past_text_rows(1, 9)),
        (3, 4)
    );
    // y: 0 `a`, 1 its block, 2 `b`, 3 `c`, 4 its block, 5 `d`.
    map.set_blocks(0..4, &[block(0), block(2)]);
    let display = map.snapshot();
    let wrap = WrapMap::unwrapped(&display);
    let rows = Rows::new(&display, Some((&wrap, display.revision())));
    assert_eq!(rows.past_text_rows(0, 1), 2, "`a` and its block");
    assert_eq!(
        rows.past_text_rows(0, 3),
        5,
        "`a`, `b` and `c`, and the blocks"
    );
    assert_eq!(rows.past_text_rows(1, 1), 3, "from a block, `b`");
    assert_eq!(rows.past_text_rows(2, 9), 6, "past the last, the count");
}
