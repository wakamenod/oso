//! A review's two panes dropped while a tree that showed them was out of the frame (ADR 0121,
//! ADR 0122): the review remembers their buffers, and a pair of such a tree coming back shows
//! its panes again, made again empty for the host to fill, their first texts going in whole.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads.

use crate::buffer::BufferId;
use crate::editor::{Editor, ReviewId};

/// The most pairs of panes' buffers a review remembers it dropped, for trees out of the frame.
const GONE: usize = 8;

impl Editor {
    /// Remembers `buffers`, the review `id`'s panes just dropped, for a tree out of the frame
    /// whose pair may still show them; the oldest goes past [`GONE`].
    pub(super) fn note_panes_gone(&mut self, id: ReviewId, buffers: [BufferId; 2]) {
        if let Some(open) = self.reviews.get_mut(id) {
            if open.panes_gone.len() == GONE {
                open.panes_gone.remove(0);
            }
            open.panes_gone.push(buffers);
        }
    }

    /// The pane a window of a tree just put back shows in place of `dropped`, a pane's buffer
    /// dropped while the tree was out of the frame, as no window in it showed the panes: the
    /// review's pane of the same side, both made again empty if it has none, which the host
    /// then fills, their first texts going in whole. None where `dropped` was no pane of a
    /// review still open.
    pub(in crate::editor) fn review_pane_again(&mut self, dropped: BufferId) -> Option<BufferId> {
        let (id, side) = self.reviews.open.iter().find_map(|open| {
            let side = (open.panes_gone.iter())
                .find_map(|gone| gone.iter().position(|b| *b == dropped))?;
            Some((open.id, side))
        })?;
        if let Some((old, new)) = self.review_panes(id) {
            return Some([old, new][side]);
        }
        let buffers = self.make_review_panes(id);
        if let Some(panes) = (self.reviews.get_mut(id)).and_then(|open| open.panes.as_mut()) {
            panes.fresh = true;
        }
        Some(buffers[side])
    }
}
