//! How the windows that show a buffer lay it out and move through it: whether its long lines
//! wrap (ADR 0100), its goal column (ADR 0190), and how it would show with an edit not made,
//! which `M-y` draws behind its float (ADR 0233, PR F).
//!
//! Must not depend on: `window` or `editor`; a buffer does not know its windows.

use std::ops::Range;

use super::Buffer;
use crate::display_map::{DisplaySnapshot, EditKind};
use crate::syntax::{Highlights, Splice};

impl Buffer {
    /// Whether its long lines wrap in the windows that show it, each at its own width, rather
    /// than run past the right edge (ADR 0100).
    pub fn wraps(&self) -> bool {
        self.wraps
    }

    /// The display model with its inlay hints, for what draws, wraps, scrolls or takes a click
    /// (ADR 0369). [`Buffer::display`] has none, and is what everything else reads. O(1).
    pub fn drawn(&self) -> DisplaySnapshot {
        self.display.drawn().at_revision(self.revision)
    }

    /// Whether its windows keep rows that follow its edits' splices: while it wraps, or while
    /// it has rows of their own height, blocks (ADR 0250) or scaled lines (ADR 0246), which
    /// its windows keep in rows that do not wrap.
    pub(crate) fn keeps_rows(&self) -> bool {
        self.wraps || {
            let display = self.display.snapshot();
            display.has_blocks() || display.has_scaled_lines()
        }
    }

    /// The columns of a window `columns` wide that its wrapped lines take: no more than its limit's
    /// and the wrap mark's after them (ADR 0327).
    pub(crate) fn wrap_columns(&self, columns: usize) -> usize {
        (self.text_width).map_or(columns, |width| columns.min(width.saturating_add(1)))
    }

    /// Holds its wrapped lines' rows to `width` cells, or to the window's with none.
    pub(crate) fn set_text_width(&mut self, width: Option<usize>) {
        self.text_width = width;
    }

    /// Lets a view of it start inside any of its blocks (ADR 0246, "A picture that fits, as
    /// amended").
    pub(crate) fn scroll_into_blocks(&mut self) {
        self.display.scroll_into_blocks();
    }

    /// Wraps its long lines or not. The editor brings its windows along.
    pub(crate) fn set_wraps(&mut self, wraps: bool) {
        self.wraps = wraps;
    }

    /// The display column, in cells, that `next-line` and `previous-line` go to in every line
    /// they reach, as Emacs's buffer-local `goal-column`. `None` while none is set. A restart
    /// does not carry it.
    pub fn goal_column(&self) -> Option<usize> {
        self.goal_column
    }

    /// Sets the goal column, in cells, or clears it with `None`.
    pub fn set_goal_column(&mut self, cells: Option<usize>) {
        self.goal_column = cells;
    }

    /// Its display model and highlights as they would be with each range of `edits` replaced
    /// by its text, the buffer left as it is: copies of its own, which share all they do not
    /// change, so O(log n) an edit plus the bytes it puts in. The ranges are in order and do
    /// not overlap. New text takes the highlight of the byte before it, as an edit's does until
    /// the worker reports, and nothing is parsed. With its hints, as [`Buffer::drawn`].
    pub(crate) fn spliced_display(
        &self,
        edits: &[(Range<usize>, &str)],
    ) -> (DisplaySnapshot, Option<Highlights>) {
        let mut text = self.text.clone();
        let mut display = self.display.clone();
        // From the last, so that each range is still where it was.
        for (range, inserted) in edits.iter().rev() {
            let edit = text.replace(range.clone(), inserted);
            display.sync_replaced(
                &text,
                &edit,
                range.clone(),
                inserted.len(),
                EditKind::Spliced,
            );
        }
        let highlights = self.highlights().cloned().map(|mut highlights| {
            let splices: Vec<Splice> = (edits.iter())
                .map(|(range, inserted)| Splice {
                    start: range.start,
                    old_len: range.len(),
                    new_len: inserted.len(),
                })
                .collect();
            highlights.splice(&splices);
            highlights
        });
        (display.drawn(), highlights)
    }
}

#[cfg(test)]
mod tests {
    use crate::buffer::Buffer;

    #[test]
    fn a_new_buffer_has_no_goal_column_until_one_is_set() {
        let mut buffer = Buffer::from_text("a", "abc");
        assert_eq!(buffer.goal_column(), None);
        buffer.set_goal_column(Some(7));
        assert_eq!(buffer.goal_column(), Some(7));
        buffer.set_goal_column(None);
        assert_eq!(buffer.goal_column(), None);
    }
}
