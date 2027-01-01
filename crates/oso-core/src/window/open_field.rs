//! The field of a table that one window shows whole, though it is wider than a column may be (ADR 0384,
//! step 5): which it is, and the lines it is broken into at its column's width.
//!
//! Must not depend on: `editor` or `command`.
//!
//! - Of a field with line breaks only the line that holds the cursor is open.
//! - The lines are found from the field's start each time, as far as [`MOST_LINES`], so an edit in a long one
//!   costs its length.

use std::ops::{ControlFlow, Range};

use crate::display_map::wrap_map::LineAlone;
use crate::display_map::{CellKind, DisplayCluster, DisplaySnapshot, Preedit, row_clusters};
use crate::selection::OffsetEdit;

/// The most lines a field is broken into. A longer one stays cut.
const MOST_LINES: usize = 1000;

/// A window's open field, at most one, and what an edit wrote since that was last looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OpenField {
    /// Where it starts, or, of a field with line breaks, its line that is open.
    pub(crate) start: Option<usize>,
    /// From the first to the last place the last edit wrote.
    pub(crate) written: Option<Range<usize>>,
    /// Its lines as it shows, once it was laid out.
    pub(crate) lines: Option<OpenLines>,
}

/// The lines an open field is broken into.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct OpenLines {
    revision: u64,
    /// The display line it is on, what of its text is on that line, and the column where it is drawn there.
    line: usize,
    text: Range<usize>,
    column: usize,
    /// Its cells across.
    width: usize,
    /// Where each line starts: the offset, and the column on the field's line with nothing lined up, the
    /// cells of a preedit counted. Then where the last ends.
    starts: Vec<(usize, usize)>,
}

impl std::fmt::Debug for OpenLines {
    /// Leaves out the places, as they tell what the text holds.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenLines").finish_non_exhaustive()
    }
}

impl OpenLines {
    /// Breaks the field at `text`, on one line of `display`, a drawn view, into lines of `width` cells by the rules of wrapped
    /// text, with
    /// `preedit` in it at a cursor's offset. None if that makes more than [`MOST_LINES`].
    pub(crate) fn lay_out(
        display: &DisplaySnapshot,
        text: Range<usize>,
        width: usize,
        preedit: Option<(usize, &Preedit)>,
    ) -> Option<Self> {
        let drawn = display.offset_to_display_point(text.start);
        let alone = display.field_alone(text.end);
        let first = alone.offset_to_display_point(text.start);
        let preedit = preedit.map(|(cursor, preedit)| {
            let column = alone.offset_to_display_point(cursor).column;
            (column.saturating_sub(preedit.hides()), cursor, preedit)
        });
        let mut line = LineAlone::default();
        let spliced = preedit.map(|(column, _, preedit)| (column, preedit));
        let most = first.column + MOST_LINES * width;
        row_clusters(&alone, first, spliced, false, |cluster, own| {
            if cluster.kind == CellKind::LineBreak || cluster.column > most {
                return ControlFlow::Break(());
            }
            // What is composed is at the cursor.
            let offset = match preedit.filter(|_| own) {
                Some((_, cursor, _)) => cursor,
                None => cluster.offset,
            };
            line.push(DisplayCluster { offset, ..cluster });
            ControlFlow::Continue(())
        });
        let mut end = line.end().unwrap_or(first.column);
        let mut starts = Vec::from([(text.start, first.column)]);
        starts.extend(line.rows(width));
        // At its line's end nothing is after it: a cell for the cursor there.
        if alone.cut_at(text.end).is_none() {
            if end - starts[starts.len() - 1].1 >= width {
                starts.push((text.end, end));
            }
            end += 1;
        }
        if starts.len() > MOST_LINES || end > most {
            return None;
        }
        starts.push((text.end, end));
        Some(Self {
            revision: display.revision(),
            line: drawn.row,
            text,
            column: drawn.column,
            width,
            starts,
        })
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The offset where what is open starts.
    pub(crate) fn from(&self) -> usize {
        self.text.start
    }

    /// What of the text is open.
    pub(crate) fn text(&self) -> Range<usize> {
        self.text.clone()
    }

    /// The display line it is on.
    pub(crate) fn line(&self) -> usize {
        self.line
    }

    /// The columns it is drawn in, on each of its lines.
    pub(crate) fn columns(&self) -> Range<usize> {
        self.column..self.column + self.width
    }

    /// The offset where what is open ends.
    pub(crate) fn end(&self) -> usize {
        self.text.end
    }

    /// How many rows it adds under its line's.
    pub(crate) fn added(&self) -> usize {
        self.starts.len() - 2
    }

    /// Where its line `line` starts.
    pub(crate) fn start(&self, line: usize) -> usize {
        self.starts[line.min(self.added())].0
    }

    /// Where its line `line` starts and ends: offsets, each with its column ([`Self::lay_out`]).
    pub(crate) fn span(&self, line: usize) -> [(usize, usize); 2] {
        [self.starts[line], self.starts[line + 1]]
    }

    /// Which of its lines holds `offset`; the first, the row of the table, for one outside it.
    pub(crate) fn line_of(&self, offset: usize) -> usize {
        if offset < self.text.start || offset > self.text.end {
            return 0;
        }
        let lines = &self.starts[..=self.added()];
        lines
            .partition_point(|&(start, _)| start <= offset)
            .saturating_sub(1)
    }

    /// Which of its lines `cursor` is on, or `preedit` at it, and the column of the table's row that is
    /// drawn over. None for a cursor that is not in it.
    pub(crate) fn place(
        &self,
        cursor: usize,
        preedit: Option<&Preedit>,
        display: &DisplaySnapshot,
    ) -> Option<(usize, usize)> {
        if cursor < self.text.start || cursor > self.text.end {
            return None;
        }
        let column = display.buffer_point(cursor).column;
        let column = column.saturating_sub(preedit.map_or(0, Preedit::hides));
        let line = self.starts[..=self.added()]
            .partition_point(|&(_, start)| start <= column)
            .saturating_sub(1);
        Some((
            line,
            self.column + column.saturating_sub(self.starts[line].1),
        ))
    }
}

impl OpenField {
    /// Follows `edits`, one step's, in order and apart, in the window's buffer: text put at the field's
    /// start is in the field.
    pub(crate) fn follow(&mut self, edits: &[OffsetEdit]) {
        let (mut taken, mut put) = (0, 0);
        let mut written: Option<Range<usize>> = None;
        let mut start = self.start;
        for edit in edits {
            let at = edit.start - taken + put;
            if let Some(old) = self.start.filter(|&old| edit.start < old) {
                // One that reaches over the field's start leaves it where the edit ends.
                let end = edit.start + edit.old_len;
                start = Some(at + edit.new_len + old.saturating_sub(end));
            }
            taken += edit.old_len;
            put += edit.new_len;
            let end = at + edit.new_len;
            written = Some(written.map_or(at..end, |all| all.start..end));
        }
        self.start = start;
        self.written = written.or(self.written.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(start: usize, old_len: usize, new_len: usize) -> OffsetEdit {
        OffsetEdit {
            start,
            old_len,
            new_len,
        }
    }

    #[test]
    fn the_start_follows_what_is_written_before_it_alone() {
        for (edits, start) in [
            (vec![edit(3, 0, 2)], 12),
            (vec![edit(3, 2, 0), edit(8, 0, 1)], 9),
            (vec![edit(10, 0, 5)], 10),
            (vec![edit(20, 3, 0)], 10),
            (vec![edit(0, 1, 1), edit(4, 0, 4), edit(30, 1, 9)], 14),
        ] {
            let mut field = OpenField {
                start: Some(10),
                written: None,
                lines: None,
            };
            field.follow(&edits);
            assert_eq!(field.start, Some(start), "{edits:?}");
        }
        let mut field = OpenField::default();
        field.follow(&[edit(3, 0, 2), edit(8, 1, 4)]);
        assert_eq!(field.written, Some(3..14));
    }
}
