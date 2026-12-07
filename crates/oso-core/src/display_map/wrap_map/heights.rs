//! The height index (ADR 0246): rows in whole physical pixels, `y ↔ px` in one seek.
//!
//! Must not depend on: windows, fonts or the renderer.
//!
//! - Rows of text are weighed: the summary counts them, and their pixels are that count times
//!   a [`RowHeights`]'s base while seeking, so a new font size rebuilds no window's rows.
//! - A block is one row as tall as its own physical pixels (its PR 5), which the summary sums
//!   apart: a mode sets its blocks again when the scale factor changes.
//! - Rows of lines drawn at the scale (its PR 6) are counted too, and weighed by the scaled
//!   cell's height: one more count and one more term in [`Weights::px`]. That fits one scale.
//! - A `y` is a row as the screen counts them (`ys.rs`); a `px` is a pixel from the buffer's
//!   first row's top.

use std::cmp::Ordering;

use super::fit::Columns;
use super::ys::Ys;
use super::{AtY, Row, Start, WrapItem, WrapSnapshot, WrapSummary};
use crate::sum_tree::{Bias, SeekTarget};

/// The heights of a window's rows of text in whole physical pixels (ADR 0246): a base row's,
/// the font's cell height, and a scaled line's row's, the scaled font's. A block's row is as
/// tall as the block. Beside them, a cell's width and a scaled cell's, which say how many of
/// its cells a scaled line's row holds and where a pixel across it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RowHeights {
    base: u32,
    scaled: u32,
    widths: [u32; 2],
}

impl Default for RowHeights {
    /// Rows a pixel tall, as rows counted in pixels count them.
    fn default() -> Self {
        Self::new(1)
    }
}

impl RowHeights {
    /// Rows `base` pixels tall, at least 1, a scaled line's too.
    pub(crate) fn new(base: u32) -> Self {
        Self::with_scaled(base, base)
    }

    /// Rows `base` pixels tall, and a scaled line's `scaled`, each at least 1, in cells a
    /// pixel wide.
    pub(crate) fn with_scaled(base: u32, scaled: u32) -> Self {
        Self::of_cells([1, base], [1, scaled])
    }

    /// The rows of cells `base` pixels wide and tall, and a scaled line's of cells `scaled`,
    /// each at least 1.
    pub(crate) fn of_cells(base: [u32; 2], scaled: [u32; 2]) -> Self {
        Self {
            base: base[1].max(1),
            scaled: scaled[1].max(1),
            widths: [base[0].max(1), scaled[0].max(1)],
        }
    }

    /// A cell's width in pixels, a scaled line's if `scaled`.
    pub(crate) fn cell_width(self, scaled: bool) -> u32 {
        self.widths[usize::from(scaled)]
    }

    /// A text area `columns` cells wide, in its cells and in a scaled line's: as many as fit
    /// its pixels, `floor(columns × cell width / scaled cell width)` (ADR 0246).
    pub(crate) fn columns(self, columns: usize) -> Columns {
        let [base, scaled] = self.widths.map(|width| width as usize);
        Columns {
            base: columns,
            scaled: columns.saturating_mul(base) / scaled,
        }
    }

    /// The base cells under the left edge of `cells` cells of a row, a scaled line's if
    /// `scaled`: where across the frame's grid a float at a scaled cell starts (ADR 0246).
    pub(crate) fn base_cells(self, cells: usize, scaled: bool) -> usize {
        match scaled {
            true => cells.saturating_mul(self.widths[1] as usize) / self.widths[0] as usize,
            false => cells,
        }
    }

    /// The cell column of a row that holds pixel `x` from its left, a scaled line's if
    /// `scaled`.
    pub(crate) fn column_at(self, x: u32, scaled: bool) -> usize {
        (x / self.cell_width(scaled)) as usize
    }

    /// The height of a row of text in pixels, of a scaled line's if `scaled`.
    pub(crate) fn row(self, scaled: bool) -> u32 {
        match scaled {
            true => self.scaled,
            false => self.base,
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
            scaled: self.scaled as usize,
        }
    }
}

/// Pixels a row of text, and a row of a scaled line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Weights {
    pub(super) row: usize,
    pub(super) scaled: usize,
}

impl Weights {
    /// The pixels of the rows before `start`, the blocks' and scaled lines' among them.
    fn px(self, start: &Start) -> usize {
        (start.rows - start.scaled) * self.row + start.scaled * self.scaled + start.block_px
    }

    /// The pixels of `row`, a row of text.
    fn of(self, row: Row) -> usize {
        match row.scaled() {
            true => self.scaled,
            false => self.row,
        }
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
    #[cfg(test)]
    pub(crate) fn height_of(&self, y: usize, heights: RowHeights) -> u32 {
        let height = self.height_with(y, heights.weights());
        // A weight is a `u32` height.
        u32::try_from(height).unwrap_or(u32::MAX)
    }

    pub(super) fn px_count_with(&self, weights: Weights) -> usize {
        let scaled = self.scaled_rows();
        (self.row_count() - scaled) * weights.row
            + scaled * weights.scaled
            + self.tree.summary().block_px
    }

    /// The rows of lines drawn at a scale. O(1).
    pub(crate) fn scaled_rows(&self) -> usize {
        self.tree.summary().scaled
    }

    /// Whether rows are of more than one height: blocks or scaled lines are among them. O(1).
    pub(crate) fn has_tall_rows(&self) -> bool {
        self.block_rows() > 0 || self.scaled_rows() > 0
    }

    pub(super) fn height_with(&self, y: usize, weights: Weights) -> usize {
        match self.at_y(y) {
            AtY::Text(row) if self.row_scaled(row) => weights.scaled,
            AtY::Text(_) => weights.row,
            AtY::Block { row } => self.block_px_below(row),
        }
    }

    /// Whether view row `row` is of a line drawn at a scale. O(1) with none, else O(log n).
    pub(crate) fn row_scaled(&self, row: usize) -> bool {
        if self.scaled_rows() == 0 {
            return false;
        }
        let mut cursor = self.tree.cursor::<(super::ViewRows, Start)>();
        cursor.seek(&super::ViewRows(row), Bias::Right);
        let start = cursor.start().1;
        match cursor.item() {
            Some(WrapItem::Rows(rows)) => {
                rows.get(row - start.rows).is_some_and(|row| row.scaled())
            }
            _ => false,
        }
    }

    /// The pixels of the block below view row `row`, its line's last. O(log n).
    fn block_px_below(&self, row: usize) -> usize {
        let mut cursor = self.tree.cursor::<(super::ViewRows, Start)>();
        cursor.seek(&super::ViewRows(row), Bias::Right);
        let start = cursor.start().1;
        match cursor.item() {
            Some(WrapItem::Rows(rows)) => rows
                .get(row - start.rows)
                .map_or(0, |row: &Row| usize::from(row.below)),
            _ => 0,
        }
    }

    pub(super) fn top_with(&self, y: usize, weights: Weights) -> usize {
        if y >= self.y_count() {
            return self.px_count_with(weights);
        }
        if !self.has_tall_rows() {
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
        for &row in rows.iter() {
            if y == at {
                break;
            }
            px += weights.of(row);
            at += 1;
            if row.below > 0 {
                if y == at {
                    return px;
                }
                px += usize::from(row.below);
                at += 1;
            }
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
        if !self.has_tall_rows() {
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
        for &row in rows.iter() {
            let height = weights.of(row);
            if px < top + height {
                return (y, offset(px - top));
            }
            top += height;
            y += 1;
            let block = usize::from(row.below);
            if px < top + block {
                return (y, offset(px - top));
            }
            top += block;
            y += row.block_rows();
        }
        // Not reached: the seek stopped in the item that holds `px`.
        (last, 0)
    }
}

/// An offset into a row, less than its height, which is a `u32`.
fn offset(into: usize) -> u32 {
    u32::try_from(into).unwrap_or(u32::MAX)
}
