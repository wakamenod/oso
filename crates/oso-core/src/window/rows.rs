//! A window's view rows over its buffer as it shows now: its wrap's, or one a logical line
//! (ADR 0100, ADR 0103), and the rows of the blocks below lines among them (ADR 0250), one a
//! block, as tall as its pixels (ADR 0246). The rows here are counted as the screen counts them,
//! a block's row among them: what scrolling reads. A block's row holds no text, so no offset is
//! in one, and a window's top is never one: it goes to a row of text past the block or before
//! it, as [`Rows::text_row`] says.
//!
//! Must not depend on: `editor`, `command` or anything that draws.
//!
//! A table's field that a window shows whole goes on in rows under its line's, one cell high and with no list
//! of rows (ADR 0384): a place in the field is in the row of the line of it that holds that place, and the rest
//! of its line in the first.

use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::{AtY, RowHeights, WrapMap, WrapSnapshot};
use crate::motion;
use crate::window::OpenLines;

/// The rows of `wrap`, which follows its buffer at `revision`, if they are of `display`'s text:
/// of the same revision, whose length a stale wrap of a text as long would also have. `display` is
/// the drawn view, which the rows are made from (ADR 0369).
pub(crate) fn follows<'a>(
    wrap: &'a WrapMap,
    revision: u64,
    display: &DisplaySnapshot,
) -> Option<&'a WrapSnapshot> {
    debug_assert!(display.is_drawn(), "rows are read with the drawn view");
    let wrap = wrap.snapshot();
    (revision == display.revision() && wrap.len() == display.len()).then_some(wrap)
}

/// A window's view rows over its buffer as it shows now: its wrap's, or one a logical line.
#[derive(Clone, Copy)]
pub(crate) struct Rows<'a> {
    display: &'a DisplaySnapshot,
    wrap: Option<&'a WrapSnapshot>,
    /// The lines of the field that the window shows whole; never with a wrap.
    open: Option<&'a OpenLines>,
}

impl<'a> Rows<'a> {
    /// The rows of `wrap`, which follows its buffer at the revision it comes with, over
    /// `display`; or one a logical line without it, or with one whose text is not
    /// `display`'s, as the editor brings it along at the next command.
    pub(crate) fn new(display: &'a DisplaySnapshot, wrap: Option<(&'a WrapMap, u64)>) -> Self {
        Self {
            display,
            wrap: wrap.and_then(|(wrap, revision)| follows(wrap, revision, display)),
            open: None,
        }
    }

    /// With the lines of an open field, if they are of the text as it is.
    pub(crate) fn with_open(mut self, open: Option<&'a OpenLines>) -> Self {
        self.open =
            open.filter(|open| self.wrap.is_none() && open.revision() == self.display.revision());
        self
    }

    /// The lines of its open field.
    pub(crate) fn open(&self) -> Option<&'a OpenLines> {
        self.open
    }

    /// How many rows an open field adds under its line's.
    fn added(&self) -> usize {
        self.open.map_or(0, OpenLines::added)
    }

    /// The display line that row `row` is of, and which of the rows of its line it is. Without a wrap.
    pub(crate) fn line_at(&self, row: usize) -> (usize, usize) {
        match self.open.filter(|open| row > open.line()) {
            Some(open) if row <= open.line() + open.added() => (open.line(), row - open.line()),
            Some(open) => (row - open.added(), 0),
            None => (row, 0),
        }
    }

    /// How many there are, the blocks' rows among them, one a block.
    pub(crate) fn count(&self) -> usize {
        match self.wrap {
            Some(wrap) => wrap.y_count(),
            None => self.display.row_count() + self.added(),
        }
    }

    /// The row that holds `offset`; the last row of text at or past the end. Never a block's.
    pub(crate) fn row_of(&self, offset: usize) -> usize {
        let offset = offset.min(self.display.len());
        match self.wrap {
            Some(wrap) => wrap.y_of(wrap.row_of(self.display, offset)),
            None => {
                let line = self.display.offset_to_display_point(offset).row;
                match self.open {
                    Some(open) if line == open.line() => line + open.line_of(offset),
                    Some(open) if line > open.line() => line + open.added(),
                    _ => line,
                }
            }
        }
    }

    /// Where row `row` starts, clamped to the last; a block's row where the row after the
    /// block starts, as it holds no text.
    pub(crate) fn start(&self, row: usize) -> usize {
        let row = row.min(self.count() - 1);
        match self.wrap {
            Some(wrap) => match wrap.at_y(row) {
                AtY::Text(row) => wrap.row_span(self.display, row).0,
                AtY::Block { row, .. } => wrap.row_span(self.display, row).1,
            },
            None => match (self.line_at(row), self.open) {
                ((_, within), Some(open)) if within > 0 => open.start(within),
                ((line, _), _) => motion::line_start(self.display, line),
            },
        }
    }

    /// `row` as the top of a view whose top was row `was`. Going up, a row that a hint wider than
    /// the window fills holds no text, so its start is a later row's (ADR 0369): the first row
    /// above whose own start it is.
    pub(crate) fn top_from(&self, row: usize, was: usize) -> usize {
        let mut top = row;
        while top > 0 && top < was && self.row_of(self.start(top)) >= was {
            top -= 1;
        }
        top
    }

    /// Whether any row is a block's (ADR 0250). O(1).
    pub(crate) fn has_blocks(&self) -> bool {
        self.wrap.is_some_and(|wrap| wrap.block_rows() > 0)
    }

    /// Whether rows are of more than one height: a block's or a scaled line's are among them
    /// (ADR 0246), so that they are placed and scrolled by pixels. O(1).
    pub(crate) fn has_tall_rows(&self) -> bool {
        self.wrap.is_some_and(WrapSnapshot::has_tall_rows)
    }

    /// `row` if it holds text; in a block, the first row of text after the block when going
    /// `down` and one follows, and else its line's last row, just above it. A window's top and
    /// the rows cursors go to are such rows.
    pub(crate) fn text_row(&self, row: usize, down: bool) -> usize {
        let Some(wrap) = self.wrap.filter(|wrap| wrap.block_rows() > 0) else {
            return row;
        };
        match wrap.at_y(row) {
            AtY::Text(_) => row.min(self.count() - 1),
            AtY::Block { row: line_row } => {
                let after = row + 1;
                if down && after < self.count() {
                    after
                } else {
                    wrap.y_of(line_row)
                }
            }
        }
    }

    /// The rows of the block below row `y`: 1, or 0 if none follows it. O(1) with no blocks,
    /// else O(log n).
    pub(crate) fn block_below(&self, y: usize) -> usize {
        let Some(wrap) = self.wrap.filter(|wrap| wrap.block_rows() > 0) else {
            return 0;
        };
        if y + 1 >= self.count() {
            return 0;
        }
        match wrap.at_y(y + 1) {
            AtY::Block { .. } => 1,
            _ => 0,
        }
    }

    /// Whether a view may start inside the block below a row that fits the window too, as a
    /// transcript's may (ADR 0246, "A picture that fits, as amended").
    pub(crate) fn blocks_scrolled_into(&self) -> bool {
        self.display.blocks_scrolled_into()
    }

    /// The row `n` rows of text past row `y`, the blocks' rows between them counted; the count
    /// of rows past the last. As each row of text is a base row tall, `n` of them past a
    /// window's top cover its pixels whatever its blocks (ADR 0246). O(1) with no blocks, else
    /// O(log n).
    pub(crate) fn past_text_rows(&self, y: usize, n: usize) -> usize {
        let Some(wrap) = self.wrap.filter(|wrap| wrap.block_rows() > 0) else {
            return y.saturating_add(n).min(self.count());
        };
        // From a block's row, the rows of text after it.
        let first = match wrap.at_y(y) {
            AtY::Text(row) => row,
            AtY::Block { row } => row + 1,
        };
        match first.saturating_add(n) {
            to if to < wrap.row_count() => wrap.y_of(to),
            _ => self.count(),
        }
    }

    /// Whether rows wrap: not while the window is too narrow to wrap, when they are one a
    /// logical line and scroll sideways as a window that does not wrap (ADR 0104).
    pub(crate) fn wrapped(&self) -> bool {
        self.wrap.is_some_and(WrapSnapshot::wraps)
    }

    /// The wrap they come from, if they wrap.
    pub(crate) fn wrap(&self) -> Option<&'a WrapSnapshot> {
        self.wrap
    }
}

/// Rows in pixels (ADR 0246): through the wrap's height index, or of the base height each with
/// no wrap.
impl Rows<'_> {
    /// The pixels all rows take, the blocks' among them.
    pub(crate) fn px_count(&self, heights: RowHeights) -> usize {
        match self.wrap {
            Some(wrap) => wrap.px_count(heights),
            None => heights.uniform_top(self.count(), self.count()),
        }
    }

    /// The pixel top of row `row`; past the last, their bottom.
    pub(crate) fn top(&self, row: usize, heights: RowHeights) -> usize {
        match self.wrap {
            Some(wrap) => wrap.top_of(row, heights),
            None => heights.uniform_top(row, self.count()),
        }
    }

    /// The row that holds pixel `px`, and how far into it; past the end, the last row's last
    /// pixel.
    pub(crate) fn at_px(&self, px: usize, heights: RowHeights) -> (usize, u32) {
        match self.wrap {
            Some(wrap) => wrap.at_px(px, heights),
            None => heights.uniform_at(px, self.count()),
        }
    }
}

#[cfg(test)]
#[path = "rows_tests.rs"]
mod tests;
