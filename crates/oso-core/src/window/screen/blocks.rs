//! The rows of blocks below lines on a screen (ADR 0250): one a block, after its line's last
//! row, which holds no text and is as tall as the block (ADR 0246).
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use super::{Screen, ScreenRow};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::{AtY, WrapSnapshot};

/// The row of a block below a line (ADR 0250): the key its mode gave it, by which it knows what
/// to draw over it. The row's [`height`](ScreenRow::height) is the block's (ADR 0246).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ScreenBlock {
    pub key: u64,
    /// Whether it is no block but a row that a table's open field adds under its line's (ADR 0384), one cell
    /// high, over which the field is drawn.
    pub of_field: bool,
}

impl Screen {
    /// Adds the row of the block below line `line`, whose last row ends at `end`, if one shows
    /// there and it holds fewer than `wanted` rows (ADR 0250).
    pub(super) fn push_block(
        &mut self,
        display: &DisplaySnapshot,
        (line, end): (usize, usize),
        wanted: usize,
    ) {
        let Some(block) = display.block_below(line, end) else {
            return;
        };
        if self.full(wanted) {
            return;
        }
        let height = u32::from(block.height);
        self.filled += height as usize;
        self.rows.push(ScreenRow {
            line,
            column: usize::MAX,
            end_column: usize::MAX,
            continues: false,
            start: end,
            end,
            indent: 0,
            block: Some(ScreenBlock {
                key: block.key,
                of_field: false,
            }),
            top: 0,
            height,
            scaled: false,
        });
    }
}

impl Screen {
    /// Adds a row that an open field adds under line `line`, which ends at `end`.
    pub(super) fn push_of_field(&mut self, (line, end): (usize, usize)) {
        self.rows.push(ScreenRow {
            line,
            column: usize::MAX,
            end_column: usize::MAX,
            continues: false,
            start: end,
            end,
            indent: 0,
            block: Some(ScreenBlock {
                key: 0,
                of_field: true,
            }),
            top: 0,
            height: self.heights.row(false),
            scaled: false,
        });
    }
}

/// The wrap's row at `y`, or the line's last row before the block that `y` is.
pub(super) fn text_row(wrap: &WrapSnapshot, y: usize) -> usize {
    match wrap.at_y(y) {
        AtY::Text(row) | AtY::Block { row } => row,
    }
}
