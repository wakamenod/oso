//! A review's current hunk (ADR 0201): the hunk the person is on, which `n` and `p` move and the
//! modeline counts, as ediff's current difference.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.
//!
//! - It is the hunk the selected window's cursor was in last, a hunk's header, lines, cards and
//!   filler rows counting as in it, kept while the cursor is between hunks, until it enters
//!   another; as a review opens, before the cursor is in any, its first hunk.
//! - It is tracked after each command. A review's new text may give a hunk's index to another
//!   hunk, so it is found again by its first changed line, as a cursor is carried, and forgotten
//!   if that line is in no hunk now.
//! - What a row is comes from the review's rows, never from its text.

use crate::editor::{Editor, ReviewId};
use crate::review::{Rows, Side};

/// A review's current hunk: its file, its index, and its first changed line in the unified rows,
/// a side and a number, by which a new text finds it again.
#[derive(Debug)]
pub(super) struct Current {
    pub(super) path: Box<[u8]>,
    pub(super) hunk: usize,
    pub(super) first: Option<(Side, u32)>,
}

/// The first changed line of hunk `hunk` of the file at `path` in `rows`: its first row that
/// shows a line of a side, past its header if it has one.
fn first_line(rows: &Rows, path: &[u8], hunk: usize) -> Option<(Side, u32)> {
    let lines = rows.hunk_lines(path, hunk)?;
    lines.into_iter().find_map(|line| {
        let row = rows.at(line)?;
        matches!(row.kind, crate::review::RowKind::Lines { .. })
            .then(|| row.line())
            .flatten()
    })
}

impl Editor {
    /// Whether `buffer` is one of a review's two panes.
    pub(in crate::editor) fn review_panes_hold(&self, buffer: crate::buffer::BufferId) -> bool {
        self.reviews.holding(buffer).is_some_and(|open| {
            (open.panes.as_ref()).is_some_and(|panes| panes.buffers.contains(&buffer))
        })
    }

    /// The lines the current hunk takes in `buffer` if it is one of its review's two panes,
    /// which alone show it in colours of its own (ADR 0201, Q4).
    pub(in crate::editor) fn review_current_in_pane(
        &self,
        buffer: crate::buffer::BufferId,
    ) -> Option<std::ops::Range<usize>> {
        let open = self.reviews.holding(buffer)?;
        let panes = open.panes.as_ref()?;
        panes.buffers.contains(&buffer).then_some(())?;
        let current = open.current.as_ref()?;
        open.rows_of(buffer)?
            .hunk_lines(&current.path, current.hunk)
    }

    /// After the review `id` takes new texts: its current hunk found again by its first changed
    /// line, or forgotten; then the selected window's cursor, in a hunk of the review, takes it,
    /// as after a command; and with none still, the review's first hunk is.
    pub(in crate::editor) fn retrack_review_hunk(&mut self, id: ReviewId) {
        if let Some(open) = self.reviews.get_mut(id) {
            let carried = open.current.take().and_then(|current| {
                let first = current.first?;
                let line = open.rows.line_of(&current.path, Some(first))?;
                let row = open.rows.at(line)?;
                (row.line() == Some(first)).then_some(())?;
                let (_, hunk) = open.rows.hunk_at(line)?;
                Some(Current { hunk, ..current })
            });
            open.current = carried;
        }
        self.track_review_hunk();
        if let Some(open) = self.reviews.get_mut(id)
            && open.current.is_none()
            && let Some((path, hunk)) = open.rows.first_hunk()
        {
            let first = first_line(&open.rows, path, hunk);
            open.current = Some(Current {
                path: path.into(),
                hunk,
                first,
            });
        }
    }

    /// After a command: the review the selected window shows takes the hunk its cursor is in as
    /// its current one; between hunks it keeps the one it had.
    pub(in crate::editor) fn track_review_hunk(&mut self) {
        let window = &self.windows[self.selected];
        let buffer = window.buffer();
        let Some(open) = self.reviews.holding(buffer) else {
            return;
        };
        let Some(rows) = open.rows_of(buffer) else {
            return;
        };
        let text = self.shown(window).text();
        let line = text.offset_to_point(window.selections.primary().cursor).row;
        let Some((path, hunk)) = rows.hunk_at(line) else {
            return;
        };
        let held = open.current.as_ref();
        if held.is_some_and(|held| *held.path == *path && held.hunk == hunk) {
            return;
        }
        let first = first_line(&open.rows, path, hunk);
        let (id, path) = (open.id, Box::<[u8]>::from(path));
        if let Some(open) = self.reviews.get_mut(id) {
            open.current = Some(Current { path, hunk, first });
        }
    }
}

#[cfg(test)]
#[path = "current_tests.rs"]
mod tests;
