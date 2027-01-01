//! The lines of a table's open field as a screen of its own, drawn over its window's (ADR 0384, step 5).
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use std::ops::Range;

use super::{Screen, ScreenRow};
use crate::display_map::wrap_map::RowHeights;
use crate::display_map::{DisplayPoint, DisplaySnapshot, Preedit};
use crate::window::OpenLines;

impl Screen {
    /// Fills it with the lines `shown` of `open`, `skipped` cells from their left, in an area `columns` wide.
    pub(crate) fn fill_field(
        &mut self,
        (open, text): (&OpenLines, &DisplaySnapshot),
        (shown, skipped, columns): (Range<usize>, usize, usize),
        (preedit, heights): (Option<(usize, &Preedit)>, RowHeights),
    ) {
        self.clear();
        self.heights = heights;
        self.vscroll = 0;
        self.budget = None;
        self.top = 0;
        self.left = skipped;
        self.columns = columns;
        self.scaled_columns = columns;
        self.width = usize::MAX;
        self.scaled_width = usize::MAX;
        self.hides = preedit.map_or(0, |(_, preedit)| preedit.hides());
        self.preedit = preedit.map(|(cursor, preedit)| {
            let point = text.offset_to_display_point(cursor);
            let column = point.column.saturating_sub(preedit.hides());
            (DisplayPoint::new(point.row, column), preedit.cells())
        });
        for line in shown {
            let [(start, column), (end, end_column)] = open.span(line);
            self.rows.push(ScreenRow {
                line: open.line(),
                column,
                end_column,
                continues: false,
                start,
                // The cursor after the last letter is in it.
                end: end + usize::from(line == open.added()),
                indent: 0,
                block: None,
                top: 0,
                height: 0,
                scaled: false,
            });
        }
        self.place();
    }
}
