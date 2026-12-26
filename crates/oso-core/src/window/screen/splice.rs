//! A splice on a screen's line: an input method's preedit at the primary cursor (ADR 0069), or
//! a completion's preview drawn over the word before it, in place of the cells that word takes
//! (ADR 0238, (b)). What follows on its line moves by the splice's cells less those it hides.
//! These map the buffer's columns of that line to the screen's and back, for the frame's cells,
//! the diagnostics' underlines and the rows a space hangs in.
//!
//! Must not depend on: `editor`, `command` or anything that draws.

use super::Screen;
use crate::display_map::{CellKind, DisplayPoint, DisplaySnapshot};

impl Screen {
    /// The cells of the splice's line it hides from its point: a preview's word, or none.
    pub(crate) fn hides(&self) -> usize {
        self.preedit.map_or(0, |_| self.hides)
    }

    /// Where the screen shows the buffer's `point`, with a splice on its line counted: what
    /// follows the cells it hides moves by its cells less those; a point in them shows at its
    /// start; and a point at its start, `after` it, as a cursor or a region's start there,
    /// moves past a composition, which hides nothing.
    pub(crate) fn shown(&self, point: DisplayPoint, after: bool) -> DisplayPoint {
        let Some((at, cells)) = self.preedit.filter(|(at, _)| at.row == point.row) else {
            return point;
        };
        let end = at.column + self.hides;
        let column = point.column;
        let past = column > end || (column == end && (after || self.hides > 0));
        if past {
            DisplayPoint::new(point.row, (column + cells).saturating_sub(self.hides))
        } else if column > at.column {
            at
        } else {
            point
        }
    }

    /// The buffer's column of the screen's `column` on `line`; `None` in a splice's cells.
    pub(crate) fn buffer_column(&self, line: usize, column: usize) -> Option<usize> {
        match self.preedit {
            Some((at, cells)) if at.row == line && column >= at.column => {
                let past = column.checked_sub(cells).filter(|&c| c >= at.column)?;
                Some(past + self.hides)
            }
            _ => Some(column),
        }
    }

    /// Tells the last row that its line goes on at `column`.
    pub(super) fn end_at(&mut self, column: usize) {
        if let Some(row) = self.rows.last_mut() {
            row.end_column = column;
        }
    }

    /// Tells the last row where its line goes on, if it does and that is not known yet, then
    /// notes the rows a space hangs in: with a splice laid out in its line if `spliced`, whose
    /// cells come before what follows `cursor` there.
    pub(super) fn end_last_row(&mut self, display: &DisplaySnapshot, cursor: usize, spliced: bool) {
        let shown = |screen: &Self, offset: usize| {
            let point = display.offset_to_display_point(offset);
            match spliced && offset > cursor {
                true => screen.shown(point, false).column,
                false => point.column,
            }
        };
        if let Some(last) = self.rows.last().copied()
            && last.continues
            && last.end_column == usize::MAX
        {
            let column = shown(self, last.end);
            self.end_at(column);
        }
        self.find_hanging(display, spliced);
    }

    /// Notes the rows one cell wider than the wrap's width whose last cell is a U+0020, which
    /// hangs in the mark's column; a row wider than its width otherwise draws no mark
    /// (ADR 0100, ADR 0104). With a splice laid out in its line if `spliced`. One cluster read
    /// a row of that width.
    fn find_hanging(&mut self, display: &DisplaySnapshot, spliced: bool) {
        self.hanging.clear();
        let width = self.width;
        for index in 0..self.rows.len() {
            let row = self.rows[index];
            let cells = (row.end_column.saturating_sub(row.column)).saturating_add(row.indent);
            if !row.continues || cells != width.saturating_add(1) {
                continue;
            }
            // The column in the buffer's line, with the splice's cells taken out.
            let column = row.column + width - row.indent;
            let column = match spliced {
                true => self.buffer_column(row.line, column),
                false => Some(column),
            };
            // In the splice: no space of the buffer's.
            let Some(column) = column else {
                continue;
            };
            let point = DisplayPoint::new(row.line, column);
            // A fold's placeholder's space never hangs (ADR 0229).
            let space = display.clusters(point).next().is_some_and(|cluster| {
                cluster.column == column && cluster.text == " " && cluster.kind == CellKind::Text
            });
            if space {
                self.hanging.push((row.line, row.column));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_map::wrap_map::RowHeights;
    use crate::display_map::{DisplayMap, Preedit, TabWidth};
    use crate::rope::Rope;
    use crate::window::{Rows, ScreenSource, Scroll, ViewSize};

    /// A screen of `text`, unwrapped, with `preedit` at `cursor`.
    fn screen(text: &str, cursor: usize, preedit: &Preedit) -> Screen {
        let display = DisplayMap::new(&Rope::from(text), TabWidth::default()).snapshot();
        let mut out = Screen::default();
        let source = ScreenSource {
            rows: Rows::new(&display, None),
            scroll: Scroll::default(),
            size: ViewSize {
                rows: 4,
                columns: 40,
            },
            seen: usize::MAX,
            cursor,
            heights: RowHeights::default(),
            vscroll: 0,
        };
        out.fill(source, &display, Some(preedit));
        out
    }

    #[test]
    fn a_preview_shows_what_follows_the_word_after_it() {
        // `pri` at 4..7 before the cursor, drawn as `println`.
        let screen = screen("x = pri;\n", 7, &Preedit::preview("println".into(), 3));
        assert_eq!(screen.preedit(), Some((DisplayPoint::new(0, 4), 7)));
        assert_eq!(screen.hides(), 3);
        let shown = |column, after| screen.shown(DisplayPoint::new(0, column), after).column;
        assert_eq!(shown(2, false), 2, "before it");
        assert_eq!(shown(4, true), 4, "its start");
        assert_eq!(shown(5, false), 4, "in the word, at its start");
        assert_eq!(
            (shown(7, false), shown(7, true)),
            (11, 11),
            "the cursor, after it"
        );
        assert_eq!(shown(8, false), 12);
        assert_eq!(screen.buffer_column(0, 12), Some(8));
        assert_eq!(screen.buffer_column(0, 11), Some(7));
        assert_eq!(screen.buffer_column(0, 6), None, "in the preview");
        assert_eq!(screen.buffer_column(0, 3), Some(3));
        assert_eq!(
            screen.shown(DisplayPoint::new(1, 0), true).column,
            0,
            "another line"
        );
    }

    #[test]
    fn a_composition_pushes_what_follows_its_point() {
        let screen = screen("abcd\n", 2, &Preedit::new("かな".into(), None));
        assert_eq!(screen.hides(), 0);
        let shown = |column, after| screen.shown(DisplayPoint::new(0, column), after).column;
        assert_eq!((shown(2, false), shown(2, true)), (2, 6));
        assert_eq!(shown(3, false), 7);
        assert_eq!(screen.buffer_column(0, 6), Some(2));
        assert_eq!(screen.buffer_column(0, 4), None);
    }
}
