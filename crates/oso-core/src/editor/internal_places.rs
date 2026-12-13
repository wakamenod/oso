//! Going to and from an internal buffer such as `*Messages*`, and back to where the window
//! was (ADR 0053, ADR 0063); and the places a state handoff brings back (ADR 0090, ADR 0112).
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use super::Editor;
use crate::buffer::BufferId;
use crate::selection::SelectionSet;
use crate::window::{Scroll, WindowId};

impl Editor {
    /// Where the window `id` goes back to through the internal buffers it has gone to, if it is
    /// on one and that buffer still exists, for a state handoff of every window (ADR 0112).
    pub fn place_behind_internal_of(
        &self,
        id: WindowId,
    ) -> Option<(BufferId, &SelectionSet, Scroll)> {
        let window = self.window_by_id(id)?;
        if !self.shown(window).is_internal() {
            return None;
        }
        let first = *window.way_back().first()?;
        let buffer = self.buffer(first)?;
        if buffer.is_internal() {
            return None;
        }
        let (_, place) = window.places().find(|(id, _)| *id == first)?;
        Some((first, &place.selections, place.scroll))
    }

    /// Puts `selections` and `scroll` in the place the tiled window keeps for `buffer`, which
    /// it no longer shows, for positions a state handoff brought that waited for their file
    /// (ADR 0090). Showing it again clips them to its text. Returns whether the window keeps
    /// such a place.
    pub fn restore_kept_place(
        &mut self,
        buffer: BufferId,
        selections: SelectionSet,
        scroll: Scroll,
    ) -> bool {
        self.restore_kept_place_in(self.tiled_id(), buffer, selections, scroll)
    }

    /// [`Editor::restore_kept_place`] for the window `id`, selected or not (ADR 0112).
    pub fn restore_kept_place_in(
        &mut self,
        id: WindowId,
        buffer: BufferId,
        selections: SelectionSet,
        scroll: Scroll,
    ) -> bool {
        let Some(index) = self.window_index(id) else {
            return false;
        };
        match self.windows[index].places_mut().get_mut(buffer) {
            Some(place) => {
                place.selections = selections;
                place.scroll = scroll;
                place.tail = false;
                true
            }
            None => false,
        }
    }

    /// Shows the internal buffer `id`, to come back from later. If the window has already come
    /// through it, this goes back to it, so that going between two of them cannot grow the way.
    pub(super) fn go_to_internal(&mut self, id: BufferId) {
        // From the side window, the tree's window selected last goes there (ADR 0121).
        let index = self.leave_side_at();
        let window = &mut self.windows[index];
        let shown = window.buffer();
        let way_back = window.way_back_mut();
        match way_back.iter().position(|other| *other == id) {
            Some(index) => way_back.truncate(index),
            None => way_back.push(shown),
        }
        self.show(id);
    }

    /// Goes back to where the window was before the internal buffer it is on, or to
    /// `*scratch*` if that buffer has gone.
    pub(super) fn leave_internal(&mut self) {
        let index = self.leave_side_at();
        let back = self.windows[index].way_back_mut().pop();
        self.go_back(back);
    }

    /// Shows `back` where the window was in it, or `*scratch*` if it has gone.
    pub(super) fn go_back(&mut self, back: Option<BufferId>) {
        match back.filter(|id| self.buffer(*id).is_some()) {
            Some(id) => self.show(id),
            None => {
                let scratch = self.scratch();
                self.show(scratch);
            }
        }
    }

    /// Shows `*Messages*` in the selected window, with its last row in view. From
    /// `*Messages*`, goes back to where the window was. Does nothing while a prompt is open,
    /// as a prompt's window always shows its own buffer (ADR 0072).
    pub fn toggle_messages(&mut self) {
        if !self.prompts.is_empty() {
            return;
        }
        self.leave_side();
        if self.window().buffer() != self.messages_buffer {
            self.go_to_internal(self.messages_buffer);
            let (window, buffer) = self.current_mut();
            window.selections = SelectionSet::new(buffer.text().len());
            self.follow_cursor();
            return;
        }
        self.leave_internal();
    }
}
