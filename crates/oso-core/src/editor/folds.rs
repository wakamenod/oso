//! Folding a buffer's text (ADR 0229): hiding a range behind a placeholder in every window
//! that shows the buffer, and showing it again, for Org's visibility commands (ADR 0228,
//! step 10) to call.
//!
//! Must not depend on: `command` or `keymap`.
//!
//! - Folds are the buffer's, in its `DisplayMap`: every window on it shows the same ones, as
//!   in Emacs. They are not saved and not undone.
//! - A fold change changes no byte and no revision of the buffer, which syntax, servers and
//!   completion key on; what shows changes. Each window on the buffer, and the `C-x b`
//!   preview's rows of it, take its display lines again in the same call, so that no wrap
//!   made before it is read after it.

use std::ops::Range;

use super::Editor;
use crate::buffer::{BufferId, Rewrap};

impl Editor {
    /// Hides `range` of buffer `id` behind `placeholder`, as Emacs adds an invisible overlay
    /// with an ellipsis: the folds inside it stay folded inside it, inside a fold it goes
    /// inside that one, and folding a fold's range again changes its placeholder. Its ends go
    /// to the starts of the display clusters they are in. False, changing nothing, for a range
    /// that hides nothing, a placeholder longer than
    /// [`MAX_PLACEHOLDER_BYTES`](crate::display_map::MAX_PLACEHOLDER_BYTES) or holding a
    /// control or an invisible character, or a buffer that is gone.
    pub fn fold(&mut self, id: BufferId, range: Range<usize>, placeholder: &str) -> bool {
        let folded = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.fold(range, placeholder));
        if folded {
            self.folds_changed(id);
        }
        folded
    }

    /// Shows the outermost folds of buffer `id` that meet `range`; the folds inside them stay
    /// folded, as Emacs's nested overlays do. An empty range meets the fold that holds its
    /// offset or starts there. Whether it showed one.
    pub fn unfold(&mut self, id: BufferId, range: Range<usize>) -> bool {
        let shown = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.unfold(range));
        if shown {
            self.folds_changed(id);
        }
        shown
    }

    /// Brings the windows showing `id`, and the preview's rows of it, to its folds as they
    /// are now: each wrap starts over from its view, as for a text no splice led to.
    fn folds_changed(&mut self, id: BufferId) {
        let Some(display) = self.buffer(id).map(crate::buffer::Buffer::display) else {
            return;
        };
        let moved =
            self.moved_views_to(id, &display, &Rewrap::Whole, |window| window.scroll().start);
        self.commit_views(id, moved);
        if self
            .preview_wrap
            .as_ref()
            .is_some_and(|kept| kept.shows(id))
        {
            self.preview_wrap = None;
            self.fit_preview();
        }
    }
}

#[cfg(test)]
mod tests;
