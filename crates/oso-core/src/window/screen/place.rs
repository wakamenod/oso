//! Where a screen's rows are in pixels (ADR 0246): each row's top, from the first row's, and its
//! height, by the kind of row it is, and the row a pixel is in, for a click.
//!
//! Must not depend on: `editor`, `command` or anything that draws.
//!
//! Rows of one height, as a buffer with no taller row has, cost a pass of an addition a row in
//! view, and a click a search over them.

use super::Screen;

impl Screen {
    /// Gives each row its top and height: a block's rows the heights' block row's, the others a
    /// row of text's.
    pub(super) fn place(&mut self) {
        let (text, block) = (self.heights.text_row(), self.heights.block_row());
        let mut top = 0_u32;
        for row in &mut self.rows {
            row.top = top;
            row.height = if row.block.is_some() { block } else { text };
            top = top.saturating_add(row.height);
        }
    }

    /// The index of the row that holds pixel `y`, counted from the window's top, which is
    /// [`Screen::vscroll`] below the first row's: a row's top pixel is its own. `None` past the
    /// last row's bottom. A search, so it costs no more with more rows.
    pub fn row_at(&self, y: u32) -> Option<usize> {
        let y = y.saturating_add(self.vscroll);
        let index = self
            .rows
            .partition_point(|row| row.top <= y)
            .checked_sub(1)?;
        let row = &self.rows[index];
        (y - row.top < row.height).then_some(index)
    }
}
