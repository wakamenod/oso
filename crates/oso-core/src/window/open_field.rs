//! The field of a table that one window shows whole, though it is wider than a column may be (ADR 0384,
//! step 5).
//!
//! Must not depend on: `editor` or `command`.

use std::ops::Range;

use crate::selection::OffsetEdit;

/// A window's open field, at most one, and what an edit wrote since that was last looked at.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct OpenField {
    /// Where it starts.
    pub(crate) start: Option<usize>,
    /// From the first to the last place the last edit wrote.
    pub(crate) written: Option<Range<usize>>,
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
            };
            field.follow(&edits);
            assert_eq!(field.start, Some(start), "{edits:?}");
        }
        let mut field = OpenField::default();
        field.follow(&[edit(3, 0, 2), edit(8, 1, 4)]);
        assert_eq!(field.written, Some(3..14));
    }
}
