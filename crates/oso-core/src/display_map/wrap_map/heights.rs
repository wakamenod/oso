//! The height index (ADR 0246): rows in whole physical pixels, `y ↔ px` in one seek.
//!
//! Must not depend on: windows, fonts or the renderer.
//!
//! - The summary holds no pixels. It counts rows by kind, rows of text and the blocks' rows
//!   (ADR 0250), and a prefix's pixels are those counts weighed by a [`RowHeights`] while
//!   seeking. A new font size or scale factor then rebuilds no window's rows, and edits, jobs
//!   and reports need no metrics.
//! - Each later kind of height is one more count and one more term in [`Weights::px`]:
//!   blocks in logical pixels (ADR 0246's PR 5), and rows at one scale (its PR 6).
//! - A `y` is a row as the screen counts them (`ys.rs`); a `px` is a pixel from the buffer's
//!   first row's top.
#![cfg_attr(
    not(test),
    expect(dead_code, reason = "ADR 0246's PR 3 scrolls by them")
)]

use std::cmp::Ordering;

use super::ys::Ys;
use super::{AtY, Start, WrapItem, WrapSnapshot, WrapSummary};
use crate::sum_tree::{Bias, SeekTarget};

/// The heights of a window's rows in whole physical pixels (ADR 0246): a base row's, the
/// font's cell height. A block's rows are base rows until blocks have pixel heights, but in
/// tests, which weigh them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowHeights {
    base: u32,
    block: u32,
}

impl Default for RowHeights {
    /// Rows a pixel tall, as rows counted in pixels count them.
    fn default() -> Self {
        Self::new(1)
    }
}

impl RowHeights {
    /// Rows `base` pixels tall, at least 1.
    pub(crate) fn new(base: u32) -> Self {
        let base = base.max(1);
        Self { base, block: base }
    }

    /// The same with a block's rows `block` pixels tall, at least 1, for tests.
    #[cfg(test)]
    pub(crate) fn with_block_row(self, block: u32) -> Self {
        Self {
            block: block.max(1),
            ..self
        }
    }

    /// A base row's height in pixels.
    pub(crate) fn base(self) -> u32 {
        self.base
    }

    /// The height of a row of text in pixels.
    pub(crate) fn text_row(self) -> u32 {
        self.base
    }

    /// The height of a row of a block in pixels.
    pub(crate) fn block_row(self) -> u32 {
        self.block
    }

    /// The top of row `y` of `count` rows of the base height; past the last, their bottom.
    pub(crate) fn uniform_top(self, y: usize, count: usize) -> usize {
        y.min(count) * self.base as usize
    }

    /// The row of `count` rows of the base height that holds `px`, and how far into it; past
    /// the end, the last row's last pixel.
    pub(crate) fn uniform_at(self, px: usize, count: usize) -> (usize, u32) {
        let base = self.base as usize;
        let at = px.min(count.max(1) * base - 1);
        // Below `base`, which is a `u32`.
        (at / base, (at % base) as u32)
    }

    fn weights(self) -> Weights {
        Weights {
            row: self.base as usize,
            block_row: self.block as usize,
        }
    }
}

/// Pixels a row of each kind. Only tests weigh the kinds apart, until a kind has heights of its
/// own (ADR 0246, PRs 5 and 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Weights {
    pub(super) row: usize,
    pub(super) block_row: usize,
}

impl Weights {
    /// The pixels of the rows before `start`.
    fn px(self, start: &Start) -> usize {
        start.rows * self.row + start.blocks * self.block_row
    }
}

/// A pixel to seek, compared with the pixels before a position.
struct Px {
    px: usize,
    weights: Weights,
}

impl SeekTarget<WrapSummary, Start> for Px {
    fn cmp_position(&self, position: &Start) -> Ordering {
        self.px.cmp(&self.weights.px(position))
    }
}

impl WrapSnapshot {
    /// The pixels all rows take, the blocks' among them. O(1).
    pub(crate) fn px_count(&self, heights: RowHeights) -> usize {
        self.px_count_with(heights.weights())
    }

    /// The pixel top of row `y`, as the screen counts rows; past the last, their bottom. O(1)
    /// with no blocks, else O(log n).
    pub(crate) fn top_of(&self, y: usize, heights: RowHeights) -> usize {
        self.top_with(y, heights.weights())
    }

    /// The row `y` that holds pixel `px`, and how far into it; past the end, the last row's
    /// last pixel. A row's top pixel is its own. O(1) with no blocks, else O(log n).
    pub(crate) fn at_px(&self, px: usize, heights: RowHeights) -> (usize, u32) {
        self.at_px_with(px, heights.weights())
    }

    /// The height of row `y` in pixels, clamped to the last. O(1) with no blocks, else
    /// O(log n).
    pub(crate) fn height_of(&self, y: usize, heights: RowHeights) -> u32 {
        let height = self.height_with(y, heights.weights());
        // A weight is a `u32` height.
        u32::try_from(height).unwrap_or(u32::MAX)
    }

    pub(super) fn px_count_with(&self, weights: Weights) -> usize {
        self.row_count() * weights.row + self.block_rows() * weights.block_row
    }

    pub(super) fn height_with(&self, y: usize, weights: Weights) -> usize {
        match self.at_y(y) {
            AtY::Text(_) => weights.row,
            AtY::Block { .. } => weights.block_row,
        }
    }

    pub(super) fn top_with(&self, y: usize, weights: Weights) -> usize {
        if y >= self.y_count() {
            return self.px_count_with(weights);
        }
        if self.block_rows() == 0 {
            return y * weights.row;
        }
        let mut cursor = self.tree.cursor::<(Ys, Start)>();
        cursor.seek(&Ys(y), Bias::Right);
        let start = cursor.start().1;
        let mut px = weights.px(&start);
        let mut at = start.rows + start.blocks;
        let Some(WrapItem::Rows(rows)) = cursor.item() else {
            // Lines, each one row, none with a block.
            return px + (y - at) * weights.row;
        };
        for row in rows.iter() {
            if y == at {
                break;
            }
            px += weights.row;
            at += 1;
            let below = usize::from(row.below);
            if y < at + below {
                return px + (y - at) * weights.block_row;
            }
            px += below * weights.block_row;
            at += below;
        }
        px
    }

    pub(super) fn at_px_with(&self, px: usize, weights: Weights) -> (usize, u32) {
        let last = self.y_count() - 1;
        let total = self.px_count_with(weights);
        if px >= total {
            let height = self.height_with(last, weights);
            return (last, offset(height - 1));
        }
        if self.block_rows() == 0 {
            return (px / weights.row, offset(px % weights.row));
        }
        let mut cursor = self.tree.cursor::<Start>();
        cursor.seek(&Px { px, weights }, Bias::Right);
        let start = *cursor.start();
        let mut top = weights.px(&start);
        let mut y = start.rows + start.blocks;
        let Some(WrapItem::Rows(rows)) = cursor.item() else {
            let into = px - top;
            return (y + into / weights.row, offset(into % weights.row));
        };
        for row in rows.iter() {
            if px < top + weights.row {
                return (y, offset(px - top));
            }
            top += weights.row;
            y += 1;
            let block = usize::from(row.below) * weights.block_row;
            if px < top + block {
                let into = px - top;
                return (
                    y + into / weights.block_row,
                    offset(into % weights.block_row),
                );
            }
            top += block;
            y += usize::from(row.below);
        }
        // Not reached: the seek stopped in the item that holds `px`.
        (last, 0)
    }
}

/// An offset into a row, less than its height, which is a `u32`.
fn offset(into: usize) -> u32 {
    u32::try_from(into).unwrap_or(u32::MAX)
}
