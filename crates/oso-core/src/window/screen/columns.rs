//! Where a [`Screen`]'s row draws its line's columns (ADR 0104): the column at the text area's
//! left edge, the blank cells before it (a line's prefix, ADR 0237), the columns it draws and
//! the mark's. A scaled line's row counts them all in its own cells, fewer to a row (ADR 0246).
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use std::ops::Range;

use super::{Screen, ScreenRow};

impl Screen {
    /// The cells `row` holds across the text area: its columns, or as many of a scaled line's
    /// wider cells as fit its pixels (ADR 0246).
    pub fn row_columns(&self, row: &ScreenRow) -> usize {
        match row.scaled {
            true => self.scaled_columns,
            false => self.columns,
        }
    }

    /// The cells a wrapped `row`'s text takes, as [`Screen::width`], in its own cells.
    fn row_width(&self, row: &ScreenRow) -> usize {
        match row.scaled {
            true => self.scaled_width,
            false => self.width,
        }
    }

    /// The column of `row`'s line drawn at the text area's left edge, after its [lead](Self::lead);
    /// on an indented row, the one that would be, before its first.
    pub fn origin(&self, row: &ScreenRow) -> usize {
        row.column
            .saturating_add(self.left)
            .saturating_sub(row.indent)
    }

    /// The blank cells `row` draws at the text area's left edge before its
    /// [origin](Self::origin)'s column: a line's prefix on its first row (ADR 0237), but what
    /// the window's left column scrolls away. A cell of the line's column `c` is at
    /// `lead + c - origin`.
    pub fn lead(&self, row: &ScreenRow) -> usize {
        row.indent
            .saturating_sub(row.column.saturating_add(self.left))
    }

    /// The column of `row`'s line past the last one the text area holds.
    pub fn shown_end(&self, row: &ScreenRow) -> usize {
        self.origin(row)
            .saturating_add(self.row_columns(row))
            .saturating_sub(self.lead(row))
    }

    /// Whether `row` draws the mark: it continues, and it fits in the wrap's width and the
    /// mark's column, which a space may hang in. A row wider than that, as one wrapped at a
    /// width the window has since left, or the part of a line before where rows were wrapped
    /// from, draws to the window's edge with no mark, as a row that does not wrap (ADR 0104).
    fn marked(&self, row: &ScreenRow) -> bool {
        let cells = (row.end_column.saturating_sub(row.column)).saturating_add(row.indent);
        let width = self.row_width(row);
        row.continues
            && width < self.row_columns(row)
            && (cells <= width
                || (cells == width + 1
                    && self.hanging.binary_search(&(row.line, row.column)).is_ok()))
    }

    /// The columns of its line `row` draws the clusters that start in: to the next row's
    /// start, and no further than the wrap's width on a row with the mark, which takes the
    /// column after, or than the window's edge on one without.
    pub fn drawn(&self, row: &ScreenRow) -> Range<usize> {
        let cells = if self.marked(row) {
            self.row_width(row)
        } else {
            self.row_columns(row)
        };
        let start = row.column.saturating_add(self.left);
        let end = self
            .origin(row)
            .saturating_add(cells)
            .saturating_sub(self.lead(row));
        start..row.end_column.min(end).max(start)
    }

    /// The column of `row`'s line where its clusters stop: the next row's start, and no further
    /// than the wrap's width on a row with the mark, which takes the column after. Past the
    /// window's edge on a row without, whose columns the caller cuts.
    pub fn text_end(&self, row: &ScreenRow) -> usize {
        if self.marked(row) {
            self.drawn(row).end
        } else {
            row.end_column
        }
    }

    /// The text area's column of `row`'s mark, if it draws one: the line's column there is
    /// `origin + mark - lead`.
    pub fn mark(&self, row: &ScreenRow) -> Option<usize> {
        self.marked(row).then(|| self.row_width(row))
    }
}
