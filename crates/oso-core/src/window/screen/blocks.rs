//! The rows of blocks below lines on a screen (ADR 0250): rows that hold no text, after their
//! line's last row, cut at the window's last row.
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use super::{Screen, ScreenRow};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::{AtY, WrapSnapshot};

/// A row of a block below a line (ADR 0250): which of its rows, from 0, of how many, and the
/// key its mode gave it, by which it knows what to draw over them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScreenBlock {
    pub key: u64,
    pub row: u32,
    pub rows: u32,
}

impl Screen {
    /// Adds the `rows` rows of the block below line `line`, whose last row ends at `end`,
    /// until it holds `wanted` (ADR 0250).
    pub(super) fn push_block(
        &mut self,
        display: &DisplaySnapshot,
        (line, end): (usize, usize),
        rows: usize,
        wanted: usize,
    ) {
        if rows == 0 {
            return;
        }
        let key = display.block_below(line, end).map_or(0, |block| block.key);
        let count = u32::try_from(rows).unwrap_or(u32::MAX);
        for index in 0..count {
            if self.full(wanted) {
                return;
            }
            self.filled += self.heights.block_row() as usize;
            self.rows.push(ScreenRow {
                line,
                column: usize::MAX,
                end_column: usize::MAX,
                continues: false,
                start: end,
                end,
                indent: 0,
                block: Some(ScreenBlock {
                    key,
                    row: index,
                    rows: count,
                }),
                top: 0,
                height: 0,
            });
        }
    }
}

/// The wrap's row at `y`, or the line's last row before the block that `y` is in.
pub(super) fn text_row(wrap: &WrapSnapshot, y: usize) -> usize {
    match wrap.at_y(y) {
        AtY::Text(row) | AtY::Block { row, .. } => row,
    }
}

/// The rows of the block below line `line`, which ends at `end` (ADR 0250).
pub(super) fn display_block_rows(display: &DisplaySnapshot, line: usize, end: usize) -> usize {
    display
        .block_below(line, end)
        .map_or(0, |block| usize::from(block.rows))
}
