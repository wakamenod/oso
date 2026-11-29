//! Where a native session's rows are in its buffer (ADR 0165): each row's end, in bytes, and
//! the bytes a change replaces, so that the host draws a row where it is and nothing else.
//!
//! Must not depend on: the editor or the UI; the host gives how to find a line's start.
//!
//! - Rows are only added at the end, so an added row goes after the last.
//! - A reply that grew is drawn again from the start of its line `lines` on, found by the
//!   host in the buffer's text; what the row held before that line stays.
//! - Rows that changed one after another may be put in one change ([`Placed::put_run`]), as a
//!   turn that folds or opens (ADR 0200); a row may take no bytes.

use std::ops::Range;

use super::rows::RowChange;

/// Each drawn row's end in the buffer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    ends: Vec<usize>,
}

impl Placed {
    /// How many bytes the rows take.
    pub fn end(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }

    /// Where row `row` starts.
    pub fn start(&self, row: usize) -> usize {
        row.checked_sub(1)
            .and_then(|before| self.ends.get(before).copied())
            .unwrap_or(0)
    }

    /// The row that holds byte `offset`, `None` past the last.
    pub fn row_at(&self, offset: usize) -> Option<usize> {
        let row = self.ends.partition_point(|end| *end <= offset);
        (row < self.ends.len()).then_some(row)
    }

    /// The bytes `change` replaces: none for a row added at the end, the whole row for one
    /// that changed, and from its mark's line for one that grew, `line(start, lines)` being
    /// the start of the line `lines` lines after `start` in the buffer. `None` for a change
    /// to a row not drawn, or one added past the end.
    pub fn range(
        &self,
        change: RowChange,
        line: impl FnOnce(usize, usize) -> usize,
    ) -> Option<Range<usize>> {
        let at = change.row();
        match change {
            RowChange::Added(_) => (at == self.ends.len()).then(|| self.end()..self.end()),
            RowChange::Changed(_) => (at < self.ends.len()).then(|| self.start(at)..self.ends[at]),
            RowChange::Grew { at: mark, .. } => (at < self.ends.len()).then(|| {
                let (start, end) = (self.start(at), self.ends[at]);
                line(start, mark.lines).clamp(start, end)..end
            }),
        }
    }

    /// Notes that `range`, the whole of rows `first` on, one after another, was replaced by
    /// `lengths`' bytes, each row's: their ends and the rows' after them move. O(the rows).
    pub fn put_run(&mut self, first: usize, range: Range<usize>, lengths: &[usize]) {
        let mut end = range.start;
        for (row, length) in (first..).zip(lengths) {
            end += length;
            if let Some(at) = self.ends.get_mut(row) {
                *at = end;
            }
        }
        for later in self
            .ends
            .get_mut(first + lengths.len()..)
            .unwrap_or_default()
        {
            *later = (*later + end).saturating_sub(range.end);
        }
    }

    /// Notes that `range` of row `at`, the whole row or some of it, was replaced by `length`
    /// bytes: its end and the rows after it move.
    pub fn put(&mut self, at: usize, range: Range<usize>, length: usize) {
        if at == self.ends.len() {
            self.ends.push(range.start + length);
            return;
        }
        for later in self.ends.get_mut(at..).unwrap_or_default() {
            *later = (*later + length).saturating_sub(range.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rows::RowChange;
    use super::Placed;

    #[test]
    fn a_byte_is_in_the_row_whose_end_is_past_it() {
        let mut placed = Placed::default();
        placed.put(0, 0..0, 4);
        placed.put(1, 4..4, 6);
        assert_eq!(placed.range(RowChange::Added(2), |_, _| 0), Some(10..10));
        assert_eq!(
            [0, 3, 4, 9, 10].map(|at| placed.row_at(at)),
            [Some(0), Some(0), Some(1), Some(1), None]
        );
        assert_eq!((placed.start(0), placed.start(1)), (0, 4));
        // Some of a row, as a table in it.
        placed.put(0, 1..3, 5);
        assert_eq!((placed.start(1), placed.end()), (7, 13));
        placed.put(1, 8..13, 0);
        assert_eq!((placed.start(1), placed.end()), (7, 8));
    }

    #[test]
    fn rows_one_after_another_are_put_in_one_change() {
        let mut placed = Placed::default();
        for (row, at) in (0..4).zip([0, 3, 6, 9]) {
            placed.put(row, at..at, 3);
        }
        // Rows 1 and 2 take 5 and none; row 3 moves with them.
        placed.put_run(1, 3..9, &[5, 0]);
        assert_eq!(
            (0..4).map(|row| placed.start(row)).collect::<Vec<_>>(),
            [0, 3, 8, 8]
        );
        assert_eq!(placed.end(), 11);
        // An empty row holds no byte: the next row does.
        assert_eq!(placed.row_at(8), Some(3));
    }
}
