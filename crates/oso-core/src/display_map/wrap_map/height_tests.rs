//! Tests of the height index (ADR 0246): a row's pixel top and the row at a pixel, both ways,
//! with each block's row (ADR 0250) as tall as the block, as a reference built row by row from
//! `at_y` and the display's blocks says. The proptest in `block_tests.rs` runs [`check`] over
//! folds, wrap and edits.
//!
//! Must not depend on: windows or the renderer.

use proptest::prelude::*;
use proptest::test_runner::TestCaseError;

use super::heights::Weights;
use super::*;
use crate::display_map::{Block, DisplayMap, TabWidth};
use crate::rope::Rope;

/// Each row's height, as `at_y` says what is at each `y`: a row of text's the weight's, a
/// scaled line's the scaled weight's (ADR 0246), a block's the block's below its row's line in
/// `display`, which `wrap`'s rows are of.
fn reference_heights(
    wrap: &WrapSnapshot,
    display: &DisplaySnapshot,
    weights: Weights,
) -> Vec<usize> {
    (0..wrap.y_count())
        .map(|y| match wrap.at_y(y) {
            AtY::Text(index) => match display.line_scaled(wrap.row(display, index).line) {
                true => weights.scaled,
                false => weights.row,
            },
            AtY::Block { row } => {
                let row = wrap.row(display, row);
                (display.block_below(row.line, row.end)).map_or(0, |block| block.height.into())
            }
        })
        .collect()
}

/// Checks the pixels of `wrap`, rows of `display`, against [`reference_heights`]: every row's
/// top, height and pixels at its edges, the total and past the end. Returns the tops, for
/// comparing two wraps.
pub(super) fn check(
    wrap: &WrapSnapshot,
    display: &DisplaySnapshot,
    weights: Weights,
) -> Result<Vec<usize>, TestCaseError> {
    let heights = reference_heights(wrap, display, weights);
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

fn block(line: usize, height: u32) -> Block {
    Block {
        line,
        height,
        key: 0,
    }
}

/// `text` with `blocks`, wrapped at `columns` or not, and its display.
fn wrap_with(
    text: &str,
    blocks: &[Block],
    columns: Option<usize>,
) -> (WrapSnapshot, DisplaySnapshot) {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    map.set_blocks(0..usize::MAX, blocks);
    let display = map.snapshot();
    let wrap = match columns {
        Some(columns) => WrapSnapshot::new(&display, columns),
        None => WrapSnapshot::unwrapped(&display),
    };
    (wrap, display)
}

#[test]
fn rows_with_no_blocks_are_their_index_times_the_base() {
    let heights = RowHeights::new(17);
    for columns in [None, Some(11)] {
        let (wrap, _) = wrap_with("aaaa bbbb cccc dddd\nx\n\ny", &[], columns);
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
fn a_blocks_row_is_as_tall_as_the_block_after_its_line() {
    // y: 0 `ab` 0–20, 1 the block 20–67, 2 `cd` 67–87, 3 `ef` 87–107.
    let (wrap, _) = wrap_with("ab\ncd\nef", &[block(0, 47)], None);
    let heights = RowHeights::new(20);
    assert_eq!(wrap.y_count(), 4, "one row for the block");
    assert_eq!(wrap.px_count(heights), 3 * 20 + 47);
    assert_eq!(wrap.top_of(2, heights), 67);
    assert_eq!(wrap.at_px(66, heights), (1, 46), "the block's last pixel");
    assert_eq!(wrap.at_px(67, heights), (2, 0), "a row's top is its own");
    assert_eq!(wrap.height_of(1, heights), 47);
    assert_eq!(wrap.height_of(2, heights), 20);
    // Shorter than a row of text, and a font of another size: the block keeps its pixels.
    let (wrap, _) = wrap_with("ab\ncd\nef", &[block(1, 3)], None);
    let weights = Weights {
        row: 10,
        scaled: 10,
    };
    assert_eq!(wrap.top_with(2, weights), 20);
    assert_eq!(wrap.top_with(3, weights), 23);
    assert_eq!(wrap.at_px_with(22, weights), (2, 2));
    assert_eq!(wrap.at_px_with(23, weights), (3, 0));
    assert_eq!(wrap.height_with(2, weights), 3);
    assert_eq!(wrap.px_count_with(weights), 3 * 10 + 3);
}

#[test]
fn a_row_holds_the_tallest_block_in_eight_bytes() {
    assert_eq!(std::mem::size_of::<Row>(), 8);
    let tallest = crate::display_map::MAX_BLOCK_HEIGHT;
    let (wrap, display) = wrap_with("a\nb", &[block(0, tallest + 1)], Some(20));
    let heights = RowHeights::new(20);
    assert_eq!(wrap.height_of(1, heights), tallest, "taken as the tallest");
    assert_eq!(wrap.px_count(heights), 2 * 20 + tallest as usize);
    check(
        &wrap,
        &display,
        Weights {
            row: 20,
            scaled: 20,
        },
    )
    .unwrap();
}

#[test]
fn an_empty_buffer_has_one_row() {
    let heights = RowHeights::new(20);
    let (wrap, _) = wrap_with("", &[], Some(20));
    assert_eq!(wrap.px_count(heights), 20);
    assert_eq!(
        (wrap.at_px(0, heights), wrap.at_px(500, heights)),
        ((0, 0), (0, 19))
    );
    assert_eq!(heights.uniform_at(500, 0), (0, 19));
    let (wrap, display) = wrap_with("", &[block(0, 2)], None);
    let weights = Weights {
        row: 10,
        scaled: 10,
    };
    check(&wrap, &display, weights).unwrap();
    assert_eq!(wrap.px_count_with(weights), 12);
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
        blocks in prop::collection::vec((0usize..16, 0u32..90), 0..6),
        columns in prop_oneof![Just(None), (10usize..24).prop_map(Some)],
        row in 1usize..40,
    ) {
        let blocks: Vec<Block> =
            blocks.iter().map(|&(line, height)| block(line, height)).collect();
        let (wrap, display) = wrap_with(&text, &blocks, columns);
        check(&wrap, &display, Weights { row, scaled: row })?;
        // Through the window's heights as through the weights.
        let heights = RowHeights::new(u32::try_from(row).unwrap());
        for y in 0..wrap.y_count() {
            prop_assert_eq!(wrap.top_of(y, heights), wrap.top_with(y, Weights { row, scaled: row }));
        }
    }
}
