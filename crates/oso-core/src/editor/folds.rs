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
//! - No cursor stays inside a fold (ADR 0229, 5): a fold made over one takes it to its end, as
//!   Emacs's point adjustment does for point that was already in the range, and one a command
//!   left inside a fold, as a jump does, shows that fold for good at the command's end, as
//!   Org's `org-fold-show-context` does. Every mode shows every fold over it but Org, which
//!   shows its context (ADR 0228, step 10e).
//! - isearch and query-replace show the folds over the current match for now and close them
//!   again (ADR 0229, 6); the buffer keeps them, following its edits.

use std::ops::Range;

use super::Editor;
use crate::buffer::{Buffer, BufferId, Reveal, Rewrap};
use crate::display_map::wrap_map::Splice as WrapSplice;
use crate::display_map::{DisplaySnapshot, Opened};
use crate::org::Detail;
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
            self.cursors_out_of_folds(id);
        }
        folded
    }

    /// Folds `range` of buffer `id` again in one batch, as Org's visibility commands change
    /// their outline folds (ADR 0228, step 10): every fold inside it, at any depth, goes
    /// unless `keep` keeps it, and `folds`, clipped to `range`, come in behind `placeholder`,
    /// nested with those that stay. A fold that reaches past `range` stays. The windows follow
    /// in one splice, and cursors inside a fold go to its end, as [`Editor::fold`] takes them.
    /// Whether a fold went or came. False, changing nothing, for a placeholder
    /// [`Editor::fold`] refuses while `folds` hide something, or a buffer that is gone.
    pub fn refold(
        &mut self,
        id: BufferId,
        range: Range<usize>,
        keep: impl Fn(&Range<usize>) -> bool,
        folds: &[Range<usize>],
        placeholder: &str,
    ) -> bool {
        let Some(before) = self.buffer(id).map(Buffer::display) else {
            return false;
        };
        let changed = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.refold(range.clone(), &keep, folds, placeholder));
        if changed {
            self.folds_changed(id, before, range);
            self.cursors_out_of_folds(id);
        }
        changed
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

    /// Conceals `hidden` on buffer lines `lines` of buffer `id` instead of what they concealed
    /// (ADR 0244), as Org hides its markup: each range inside one line, shown as nothing. The
    /// windows on the buffer follow in one splice over the lines, as for a fold. Whether what
    /// is concealed changed; false for a buffer that is gone.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "Org's conceals call it from ADR 0244's step 2")
    )]
    pub(crate) fn conceal(
        &mut self,
        id: BufferId,
        lines: Range<usize>,
        hidden: &[Range<usize>],
    ) -> bool {
        let Some(before) = self.buffer(id).map(Buffer::display) else {
            return false;
        };
        let changed = self
            .buffer_mut(id)
            .is_some_and(|buffer| buffer.conceal(lines.clone(), hidden));
        if changed {
            let rope = self.buffer(id).map(Buffer::text);
            let range = rope.map_or(0..0, |rope| {
                let last = rope.line_count();
                let at = |line: usize| {
                    if line < last {
                        rope.line_start(line)
                    } else {
                        rope.len()
                    }
                };
                at(lines.start)..at(lines.end)
            });
            self.folds_changed(id, before, range);
        }
        changed
    }

    /// Takes every cursor of a window on `id` that is inside a fold to the end of the
    /// outermost fold over it, as Emacs's point adjustment takes point that did not move
    /// (`adjust_point_for_property`, Emacs 32). Its mark stays.
    fn cursors_out_of_folds(&mut self, id: BufferId) {
        let Some(display) = self.buffer(id).map(Buffer::display) else {
            return;
        };
        for window in self
            .windows
            .iter_mut()
            .filter(|window| window.buffer() == id)
        {
            window.selections.update(|selection| {
                if let Some(end) = holding(&display, selection.cursor).map(|fold| fold.end) {
                    selection.move_to(end);
                }
                Ok::<(), ()>(())
            });
        }
    }

    /// Shows for good every fold over a cursor that a command left inside one, as a jump
    /// does (ADR 0229, 5), in each window; a mark inside one shows nothing. Called at the end
    /// of each command. O(windows · cursors · log f).
    pub(crate) fn show_folds_at_cursors(&mut self) {
        let mut inside = Vec::new();
        for window in &self.windows {
            let id = window.buffer();
            let Some(display) = self.buffer(id).map(Buffer::display) else {
                continue;
            };
            if display.folds_in(0..display.len()).next().is_none() {
                continue;
            }
            inside.extend(
                window
                    .selections
                    .iter()
                    .filter(|selection| holding(&display, selection.cursor).is_some())
                    .map(|selection| (id, selection.cursor)),
            );
        }
        for (id, at) in inside {
            let Some(reveal) = self.buffer(id).map(|buffer| buffer.mode().reveal()) else {
                continue;
            };
            if reveal == Reveal::Context && self.org_reveals_context(id) {
                self.org_reveal(id, at, Detail::Ancestors);
            }
            // The outermost first, then those that come out of it: every fold over the
            // cursor, or what Org's context left over it.
            while let Some(range) = self
                .buffer(id)
                .and_then(|buffer| holding(&buffer.display(), at))
            {
                if !self.unfold(id, range) {
                    break;
                }
            }
        }
    }

    /// Shows for now every fold of `id` that meets `range`, the outer ones and those inside
    /// them, as isearch shows those over its match (ADR 0229, 6). The buffer keeps them, as
    /// the edits since move them, until [`Editor::close_opened`] or [`Editor::keep_opened`].
    pub(crate) fn open_for_now(&mut self, id: BufferId, range: Range<usize>) {
        while let Some(fold) = self.buffer(id).and_then(|buffer| {
            buffer
                .display()
                .folds_in(range.clone())
                .next()
                .map(|fold| Opened {
                    range: fold.range,
                    placeholder: fold.placeholder.into(),
                })
        }) {
            if !self.unfold(id, fold.range.clone()) {
                break;
            }
            if let Some(buffer) = self.buffer_mut(id) {
                buffer.opened().push(fold);
            }
        }
    }

    /// Folds again those of the folds `id` shows for now that `keep` does not keep, inner ones
    /// first; the kept ones stay shown for now. One whose text is all gone folds nothing, as
    /// an emptied overlay hides nothing.
    pub(crate) fn close_opened(&mut self, id: BufferId, keep: impl Fn(&Range<usize>) -> bool) {
        let Some(opened) = self
            .buffer_mut(id)
            .map(|buffer| std::mem::take(buffer.opened()))
        else {
            return;
        };
        let (kept, closing): (Vec<_>, Vec<_>) =
            opened.into_iter().partition(|fold| keep(&fold.range));
        if let Some(buffer) = self.buffer_mut(id) {
            *buffer.opened() = kept;
        }
        for fold in closing.iter().rev() {
            self.fold(id, fold.range.clone(), &fold.placeholder);
        }
    }

    /// Shows the folds over `current`, a search's match in `id`, for now, and folds again
    /// those it showed for a match before that `current` does not meet, as Emacs's isearch
    /// does as it moves (`isearch-close-unnecessary-overlays`); with no match, all of them.
    pub(crate) fn show_for_match(&mut self, id: BufferId, current: Option<&Range<usize>>) {
        let meets = |range: &Range<usize>| {
            current.is_some_and(|m| range.start < m.end.max(m.start + 1) && range.end > m.start)
        };
        self.close_opened(id, meets);
        if let Some(current) = current {
            self.open_for_now(id, current.clone());
        }
    }

    /// Ends a search over `id` with point at `at`: the folds it shows for now that hold `at`
    /// stay shown for good, a fold whose end is `at` among them, and the others fold again,
    /// as Emacs's `isearch-open-necessary-overlays` does (Emacs 32).
    ///
    /// In Org, they all fold again, and if one held `at`, Org's `lineage` context shows
    /// around it, as Org's `org-fold--isearch-reveal` does, the window's cursors staying where
    /// the search left them.
    pub(crate) fn keep_opened(&mut self, id: BufferId, at: usize) {
        let org = self
            .buffer(id)
            .is_some_and(|buffer| buffer.mode().reveal() == Reveal::Context)
            && self.org_reveals_context(id);
        if org {
            let held = self.buffer_mut(id).is_some_and(|buffer| {
                buffer
                    .opened()
                    .iter()
                    .any(|fold| fold.range.start < at && at <= fold.range.end)
            });
            let kept: Vec<_> = self
                .windows
                .iter()
                .map(|window| (window.buffer() == id).then(|| window.selections.clone()))
                .collect();
            self.close_opened(id, |_| false);
            if held {
                self.org_reveal(id, at, Detail::Lineage);
            }
            for (window, selections) in self.windows.iter_mut().zip(kept) {
                if let Some(selections) = selections {
                    window.selections = selections;
                }
            }
            return;
        }
        self.close_opened(id, |range| range.start < at && at <= range.end);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.opened().clear();
        }
    }

    /// Brings the windows showing `id`, and the preview's rows of it, from its display as
    /// `before` shows it to its display as it is now, over the whole buffer: a change of what
    /// every line is drawn after (ADR 0237).
    pub(super) fn whole_display_changed(&mut self, id: BufferId, before: DisplaySnapshot) {
        let len = before.len();
        self.folds_changed(id, before, 0..len);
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

/// The outermost fold of `display` whose text holds `at` past its start, where no cursor
/// stays.
fn holding(display: &DisplaySnapshot, at: usize) -> Option<Range<usize>> {
    display
        .folds_in(at..at)
        .find(|fold| fold.range.start < at)
        .map(|fold| fold.range)
}

#[cfg(test)]
mod tests;
