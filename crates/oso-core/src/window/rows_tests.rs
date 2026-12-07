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
        rows: 2,
        key: 0,
    };
    map.set_blocks(0..3, &[block]);
    let display = map.snapshot();
    let wrap = WrapMap::unwrapped(&display);
    let rows = Rows::new(&display, Some((&wrap, display.revision())));
    let heights = RowHeights::new(10);
    // y: 0 `ab`, 1 `cd`, 2–3 the block, 4 `ef`.
    assert_eq!(rows.count(), 5);
    assert_eq!(rows.px_count(heights), 50);
    for y in 0..5 {
        assert_eq!(rows.top(y, heights), wrap.snapshot().top_of(y, heights));
        assert_eq!(rows.at_px(y * 10 + 3, heights), (y, 3));
    }
    assert_eq!(rows.at_px(39, heights), (3, 9), "the block's last pixel");
}
