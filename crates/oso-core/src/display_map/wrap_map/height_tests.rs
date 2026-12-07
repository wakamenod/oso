//! Tests of the height index (ADR 0246): a row's pixel top and the row at a pixel, both ways,
//! with blocks' rows (ADR 0250) weighed apart from rows of text, as a reference built row by row
//! from `at_y` says. The proptest in `block_tests.rs` runs [`check`] over folds, wrap and edits.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::heights::Weights;
use super::*;
use crate::display_map::{Block, DisplayMap, TabWidth};
use crate::rope::Rope;

/// Each row's height by kind, as `at_y` says what is at each `y`.
fn reference_heights(wrap: &WrapSnapshot, weights: Weights) -> Vec<usize> {
    (0..wrap.y_count())
        .map(|y| match wrap.at_y(y) {
            AtY::Text(_) => weights.row,
            AtY::Block { .. } => weights.block_row,
        })
        .collect()
}

/// Checks `wrap`'s pixels against [`reference_heights`]: every row's top, height and pixels at
/// its edges, the total and past the end. Returns the tops, for comparing two wraps.
pub(super) fn check(wrap: &WrapSnapshot, weights: Weights) -> Result<Vec<usize>, TestCaseError> {
    let heights = reference_heights(wrap, weights);
    let mut tops = Vec::with_capacity(heights.len());
    let mut top = 0;
    for (y, &height) in heights.iter().enumerate() {
        prop_assert_eq!(wrap.top_with(y, weights), top, "top of {}", y);
        prop_assert_eq!(wrap.height_with(y, weights), height, "height of {}", y);
        for into in [0, 1, height / 2, height - 1] {
            if into < height {
                let expected = (y, u32::try_from(into).unwrap());
                prop_assert_eq!(wrap.at_px_with(top + into, weights), expected);
            }
        }
        tops.push(top);
        top += height;
    }
    let last = heights.len() - 1;
    let end = (last, u32::try_from(heights[last] - 1).unwrap());
    prop_assert_eq!(wrap.px_count_with(weights), top);
    prop_assert_eq!(wrap.top_with(heights.len(), weights), top, "past the last");
    prop_assert_eq!(wrap.top_with(heights.len() + 3, weights), top);
    prop_assert_eq!(wrap.at_px_with(top, weights), end, "past the end");
    prop_assert_eq!(wrap.at_px_with(top + 1000, weights), end);
    Ok(tops)
}

fn block(line: usize, rows: u32) -> Block {
    Block { line, rows, key: 0 }
}

/// `text` with `blocks`, wrapped at `columns` or not.
fn wrap_with(text: &str, blocks: &[Block], columns: Option<usize>) -> WrapSnapshot {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    map.set_blocks(0..usize::MAX, blocks);
    let display = map.snapshot();
    match columns {
        Some(columns) => WrapSnapshot::new(&display, columns),
        None => WrapSnapshot::unwrapped(&display),
    }
}

#[test]
fn rows_with_no_blocks_are_their_index_times_the_base() {
    let heights = RowHeights::new(17);
    for columns in [None, Some(11)] {
        let wrap = wrap_with("aaaa bbbb cccc dddd\nx\n\ny", &[], columns);
        let count = wrap.y_count();
        assert_eq!(wrap.px_count(heights), count * 17);
        for y in 0..count {
            assert_eq!(wrap.top_of(y, heights), y * 17);
            assert_eq!(wrap.height_of(y, heights), 17);
            assert_eq!(wrap.at_px(y * 17 + 16, heights), (y, 16));
            assert_eq!(
                wrap.top_of(y, heights),
                heights.uniform_top(y, count),
                "as rows of one height"
            );
            assert_eq!(
                wrap.at_px(y * 17 + 5, heights),
                heights.uniform_at(y * 17 + 5, count)
            );
        }
        assert_eq!(wrap.at_px(count * 17, heights), (count - 1, 16));
    }
}

#[test]
fn a_blocks_rows_take_their_heights_after_its_line() {
    // y: 0 `ab`, 1–3 the block, 4 `cd`, 5 `ef`.
    let wrap = wrap_with("ab\ncd\nef", &[block(0, 3)], None);
    let heights = RowHeights::new(20);
    assert_eq!(wrap.px_count(heights), 6 * 20);
    assert_eq!(wrap.top_of(4, heights), 80);
    assert_eq!(wrap.at_px(79, heights), (3, 19), "the block's last pixel");
    assert_eq!(wrap.at_px(80, heights), (4, 0), "a row's top is its own");
    assert_eq!(wrap.height_of(2, heights), 20);
    let weights = Weights {
        row: 10,
        block_row: 7,
    };
    assert_eq!(wrap.top_with(1, weights), 10);
    assert_eq!(wrap.top_with(4, weights), 10 + 3 * 7);
    assert_eq!(wrap.at_px_with(30, weights), (3, 6));
    assert_eq!(wrap.at_px_with(31, weights), (4, 0));
    assert_eq!(wrap.height_with(3, weights), 7);
    assert_eq!(wrap.px_count_with(weights), 3 * 10 + 3 * 7);
}

#[test]
fn an_empty_buffer_has_one_row() {
    let heights = RowHeights::new(20);
    let wrap = wrap_with("", &[], Some(20));
    assert_eq!(wrap.px_count(heights), 20);
    assert_eq!(
        (wrap.at_px(0, heights), wrap.at_px(500, heights)),
        ((0, 0), (0, 19))
    );
    assert_eq!(heights.uniform_at(500, 0), (0, 19));
    let wrap = wrap_with("", &[block(0, 2)], None);
    let weights = Weights {
        row: 10,
        block_row: 3,
    };
    check(&wrap, weights).unwrap();
    assert_eq!(wrap.px_count_with(weights), 16);
}

#[test]
fn a_base_of_no_pixels_is_one() {
    assert_eq!(RowHeights::new(0).base(), 1);
    assert_eq!(RowHeights::new(0).uniform_at(3, 10), (3, 0));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn pixels_and_rows_agree_over_wrap_and_blocks(
        text in "[ab \n日]{0,60}",
        blocks in prop::collection::vec((0usize..16, 0u32..5), 0..6),
        columns in prop_oneof![Just(None), (10usize..24).prop_map(Some)],
        row in 1usize..40,
        block_row in 1usize..40,
    ) {
        let blocks: Vec<Block> = blocks.iter().map(|&(line, rows)| block(line, rows)).collect();
        let wrap = wrap_with(&text, &blocks, columns);
        check(&wrap, Weights { row, block_row })?;
        let heights = RowHeights::new(u32::try_from(row).unwrap());
        // With one height for every kind, the index is `y` times it.
        for y in 0..wrap.y_count() {
            prop_assert_eq!(wrap.top_of(y, heights), y * row);
        }
    }
}
