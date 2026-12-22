//! How an isearch ends (ADR 0082): where it is, as `RET` and a key it does not bind end it, as
//! its window leaves its buffer or a prompt opens over it, for a query-replace of its string,
//! and by `C-g`, which alone keeps no string.
//!
//! Must not depend on: `command` or `keymap`, or the host's window or threads.

use super::{Isearch, history_name, state};
use crate::editor::{Editor, Quit};
use crate::motion;
use crate::window::Place;

impl Editor {
    /// Ends the search where it is, as `RET` or a key isearch does not bind does: puts the
    /// string in the history, and, if the cursor moved and no region shows, the place it
    /// began on the primary cursor's mark ring. Returns whether one was under way.
    pub fn isearch_exit(&mut self) -> bool {
        let Some(state) = self.isearch.take() else {
            return false;
        };
        self.supersede_search();
        // The folds that hold point stay shown; the others fold again (ADR 0229, 6).
        let point = self.windows[self.selected].selections.primary().cursor;
        self.keep_opened(state.buffer, point);
        let secret = self.isearch_record(&state);
        let began = state.begin.selections.primary().cursor;
        let selections = &mut self.windows[self.selected].selections;
        if !selections.mark_active().is_active() && selections.primary().cursor != began {
            selections.push_primary_mark(began);
            // That it moved says the search matched: around a secret, the screen alone.
            let saved = "Mark saved where search started";
            if secret {
                self.echo_done(saved);
            } else {
                self.done(saved);
            }
        }
        true
    }

    /// Ends the search as [`Editor::isearch_exit`] does, for a query-replace of its string, a
    /// regexp if `regexp`, whose history then keeps it, and takes the cursor back to the
    /// current match's start, as Emacs's `isearch-query-replace` does, unless a region is shown
    /// that ends at the cursor and so holds the match.
    pub(in crate::editor) fn isearch_exit_to_match(&mut self, regexp: bool) {
        let Some(state) = &mut self.isearch else {
            return;
        };
        state.regexp = regexp;
        let start = state.current.as_ref().map(|range| range.start);
        self.isearch_exit();
        let Some(start) = start else {
            return;
        };
        let start = motion::cluster_start(&self.current().1.display(), start);
        let selections = &mut self.windows[self.selected].selections;
        let primary = *selections.primary();
        let region_ends_here = selections.mark_active().is_active()
            && primary.mark.is_some_and(|mark| mark < primary.cursor);
        if start < primary.cursor && !region_ends_here {
            selections.move_primary(start);
        }
    }

    /// Puts the string of a search that ended in the history of its kind, unless it is empty or
    /// was around a buffer that may hold secrets. Returns whether it was around one.
    fn isearch_record(&mut self, state: &Isearch) -> bool {
        let secret = state.around_secret || self.shows_secret();
        if !secret {
            self.histories
                .record(history_name(state.regexp), &state.string);
        }
        secret
    }

    /// Ends a search as its window is about to show another buffer or a prompt to open over
    /// it: as [`Editor::isearch_exit`] does, as Emacs's `isearch-done` ends one before another
    /// command. Where the selected window has left the search's buffer already, the string
    /// alone is kept, as the mark would go in the other buffer.
    pub(in crate::editor) fn isearch_leave(&mut self) {
        let buffer = self.windows[self.selected].buffer();
        if (self.isearch.as_ref()).is_some_and(|state| state.buffer == buffer) {
            self.isearch_exit();
        } else if let Some(state) = self.isearch.take() {
            self.supersede_search();
            self.close_opened(state.buffer, |_| false);
            self.isearch_record(&state);
        }
    }

    /// `C-g` in isearch, ADR 0072's step 5: with a failing part, a regexp that does not
    /// compile, or a search still running, goes back to the last string that matched;
    /// otherwise ends the search and puts the cursors and the view back as they were. `None`
    /// with no isearch.
    pub(in crate::editor) fn isearch_quit(&mut self) -> Option<Quit> {
        self.follow_text();
        let state = self.isearch.as_mut()?;
        let bad = matches!(state.pattern, state::Pattern::Bad(_));
        if state.failing || state.searching.is_some() || bad {
            // The newest step that did not fail, restored once.
            let mut last = None;
            while let Some(step) = state.steps.pop_back() {
                let failing = step.failing || step.invalid;
                last = Some(step);
                if !failing {
                    break;
                }
            }
            match last {
                Some(step) => self.isearch_restore(step),
                None => {
                    // What remains is the place it began.
                    state.failing = false;
                    state.searching = None;
                    state.too_long = None;
                    self.supersede_search();
                }
            }
            if let Some(state) = &mut self.isearch {
                state.failing = false;
            }
            return Some(Quit::SearchStep);
        }
        let state = self.isearch.take()?;
        self.supersede_search();
        // Every fold it showed folds again, before the cursors go back (ADR 0229, 6).
        self.close_opened(state.buffer, |_| false);
        let Place {
            mut selections,
            scroll,
            tail: _,
        } = self.native_place(state.buffer, state.begin);
        // The tiled window's, or the float's that shows a terminal's copy (ADR 0268).
        let index = self.keys_window_index();
        let (window, buffer) = self.window_mut(index);
        if window.buffer() == state.buffer {
            let display = buffer.display();
            crate::editor::follow::clip_selections(&mut selections, &display, &[], false, None);
            window.restore_positions(selections, scroll, &display);
            self.follow_window(index);
        }
        Some(Quit::Search)
    }
}

#[cfg(test)]
mod tests;
