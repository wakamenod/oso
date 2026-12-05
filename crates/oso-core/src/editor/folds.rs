//! Folding a buffer's text (ADR 0229): hiding a range behind a placeholder in every window
//! that shows the buffer, and showing it again, for Org's visibility commands (ADR 0228,
//! step 10) to call.
//!
//! Must not depend on: `command` or `keymap`.
//!
//! - Folds are the buffer's, in its `DisplayMap`: every window on it shows the same ones, as
//!   in Emacs. They are not saved and not undone.
//! - A fold change changes no byte and no revision of the buffer, which syntax, servers and
//!   completion key on; what shows changes. Each window on the buffer follows it in the same
//!   call, so that no wrap made before it is read after it: as a splice over the folds it
//!   changed, with no byte changed, rewrapped within the command's budget and left stale past
//!   it for a wrap job, as an edit is (ADR 0229, 7). The `C-x b` preview's rows of it are made
//!   again.

use std::ops::Range;

use super::Editor;
use crate::buffer::{Buffer, BufferId, Rewrap};
use crate::display_map::DisplaySnapshot;
use crate::display_map::wrap_map::Splice as WrapSplice;
use crate::rope::RopeEdit;

impl Editor {
    /// Hides `range` of buffer `id` behind `placeholder`, as Emacs adds an invisible overlay
    /// with an ellipsis: the folds inside it stay folded inside it, inside a fold it goes
    /// inside that one, and folding a fold's range again changes its placeholder. Its ends go
    /// to the starts of the display clusters they are in. False, changing nothing, for a range
    /// that hides nothing, a placeholder longer than
    /// [`MAX_PLACEHOLDER_BYTES`](crate::display_map::MAX_PLACEHOLDER_BYTES) or holding a
    /// control or an invisible character, or a buffer that is gone.
    pub fn fold(&mut self, id: BufferId, range: Range<usize>, placeholder: &str) -> bool {
        let Some(before) = self.buffer(id).map(Buffer::display) else {
            return false;
        };
        let folded = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.fold(range.clone(), placeholder));
        if folded {
            self.folds_changed(id, before, range);
        }
        folded
    }

    /// Shows the outermost folds of buffer `id` that meet `range`; the folds inside them stay
    /// folded, as Emacs's nested overlays do. An empty range meets the fold that holds its
    /// offset or starts there. Whether it showed one.
    pub fn unfold(&mut self, id: BufferId, range: Range<usize>) -> bool {
        let Some(before) = self.buffer(id).map(Buffer::display) else {
            return false;
        };
        let shown = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.unfold(range.clone()));
        if shown {
            self.folds_changed(id, before, range);
        }
        shown
    }

    /// Brings the windows showing `id`, and the preview's rows of it, from its folds as
    /// `before` shows them to its folds as they are now, after a change asked for over
    /// `range`: a splice over `range` and every fold it met before or meets now.
    fn folds_changed(&mut self, id: BufferId, before: DisplaySnapshot, range: Range<usize>) {
        let Some(display) = self.buffer(id).map(Buffer::display) else {
            return;
        };
        let len = display.len();
        let met = range.start.min(len)..range.end.max(range.start + 1).min(len);
        let mut changed = range.start.min(len)..range.end.min(len);
        for fold in before.folds_in(met.clone()).chain(display.folds_in(met)) {
            changed.start = changed.start.min(fold.range.start);
            changed.end = changed.end.max(fold.range.end);
        }
        let splice = WrapSplice {
            before,
            after: display.clone(),
            edit: RopeEdit {
                old: changed.clone(),
                new: changed,
            },
        };
        let rewrap = Rewrap::Splices(vec![splice]);
        let moved = self.moved_views_to(id, &display, &rewrap, |window| window.scroll().start);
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
