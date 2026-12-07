//! Rows as the screen counts them (ADR 0250): the view rows, and after a line's last row the
//! row of the block below it, which holds no text and is as tall as the block (ADR 0246). A `y`
//! counts them from the buffer's start.
//!
//! Must not depend on: windows or the renderer.

use super::{Start, ViewRows, WrapItem, WrapSnapshot, WrapSummary};
use crate::sum_tree::{Bias, Dimension};

/// A row counted as the screen counts them, a block's row among them (ADR 0250): a `y`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Ys(pub(super) usize);

impl Dimension<WrapSummary> for Ys {
    fn add_summary(&mut self, summary: &WrapSummary) {
        self.0 += summary.rows + summary.blocks;
    }
}

/// What is at a `y` of a [`WrapSnapshot`] (ADR 0250).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AtY {
    /// A view row.
    Text(usize),
    /// The row of the block below view row `row`, its line's last.
    Block { row: usize },
}

impl WrapSnapshot {
    /// The rows of the blocks below lines, one a block (ADR 0250), which the view rows do not
    /// count. O(1).
    pub(crate) fn block_rows(&self) -> usize {
        self.tree.summary().blocks
    }

    /// How many rows the screen counts: the view rows and the blocks' rows. O(1).
    pub(crate) fn y_count(&self) -> usize {
        self.row_count() + self.block_rows()
    }

    /// The `y` of view row `row`: the rows before it, the blocks' among them. O(1) with no
    /// blocks, else O(log n).
    pub(crate) fn y_of(&self, row: usize) -> usize {
        if self.block_rows() == 0 {
            return row;
        }
        let mut cursor = self.tree.cursor::<(ViewRows, Start)>();
        cursor.seek(&ViewRows(row), Bias::Right);
        let start = cursor.start().1;
        let before: usize = match cursor.item() {
            Some(WrapItem::Rows(rows)) => rows[..row - start.rows]
                .iter()
                .map(|row| row.block_rows())
                .sum(),
            _ => 0,
        };
        row + start.blocks + before
    }

    /// What is at `y`, clamped to the last: a view row, or a row of the block below one. O(1)
    /// with no blocks, else O(log n).
    pub(crate) fn at_y(&self, y: usize) -> AtY {
        let y = y.min(self.y_count() - 1);
        if self.block_rows() == 0 {
            return AtY::Text(y);
        }
        let mut cursor = self.tree.cursor::<(Ys, Start)>();
        cursor.seek(&Ys(y), Bias::Right);
        let start = cursor.start().1;
        let mut at = start.rows + start.blocks;
        match cursor.item() {
            Some(WrapItem::Rows(rows)) => {
                for (index, row) in rows.iter().enumerate() {
                    let below = row.block_rows();
                    if y == at {
                        return AtY::Text(start.rows + index);
                    }
                    if y <= at + below {
                        return AtY::Block {
                            row: start.rows + index,
                        };
                    }
                    at += 1 + below;
                }
                AtY::Text(start.rows + rows.len() - 1)
            }
            Some(WrapItem::Lines { .. }) => AtY::Text(start.rows + (y - at)),
            None => AtY::Text(self.row_count() - 1),
        }
    }
}
