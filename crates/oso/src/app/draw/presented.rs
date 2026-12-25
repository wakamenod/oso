//! What follows a frame: the window told that one was presented, and the next one asked for, by
//! the renderer, by a status that would read differently, or by a float that moves (ADR 0299);
//! and what ends that motion or turns it off.
//!
//! Must not depend on: how a frame is built.

use std::time::Instant;

use oso_render::Redraw;

use super::tiled::tiled_status;
use super::{App, View, echo, statuses_into};

impl View {
    /// Tells the window if a frame was presented since `before` frames were: the next waits
    /// for the display's next refresh (ADR 0258).
    pub(super) fn note_present(&mut self, before: u64, built: Instant) {
        let presented = self.render_state.presented_frames() > before;
        if presented {
            self.window
                .frame_presented(self.render_state.last_acquire_wait());
        } else {
            self.cells.leaving.settle();
        }
        // The next of a float that moves, at the second refresh from now (ADR 0258).
        if self.cells.motion.end_frame(built, presented) {
            self.window.motion_frame();
        }
    }

    /// Requests a redraw if the renderer asked for one.
    pub(in crate::app) fn redraw_if(&self, redraw: Redraw) {
        match redraw {
            Redraw::Needed => self.window.request_redraw(),
            Redraw::WhenVisible => self.window.redraw_when_visible(),
            Redraw::NotNeeded => {}
        }
    }
}

impl App {
    /// The frame was drawn, and `presented` whole or not: what of it waits for the person was shown to
    /// them, so that a key may answer it.
    pub(super) fn what_waits_was_drawn(&mut self, presented: bool) {
        self.frame_of_requests_drawn(presented);
        if presented {
            let status = tiled_status(&self.editor, &self.statuses);
            let hidden = status.is_some_and(|status| echo::prompt_hidden(&self.editor, status));
            self.agents_question_drawn(hidden);
        }
    }

    /// Asks for a frame if the modeline or the echo area would read differently from
    /// the last frame drawn or asked for. Comparing the text means no caller has anything
    /// to get wrong, and a load's progress asks only when its number changes. What was
    /// asked for counts as drawn, so a window that draws nothing is not asked again.
    pub(in crate::app) fn ask_for_a_frame_if_status_changed(&mut self) {
        // While work goes on over turns, its pace asks for frames (ADR 0119).
        if self.view.is_none() || self.slices_go_on() {
            return;
        }
        statuses_into(&self.editor, &mut self.next_statuses);
        if self.next_statuses != self.statuses {
            std::mem::swap(&mut self.statuses, &mut self.next_statuses);
            self.request_redraw();
        }
    }

    /// Reads whether the system asks for less motion: at each gain of the focus, as it is set in
    /// another app (ADR 0299).
    pub(in crate::app) fn look_at_motion(&mut self) {
        if let Some(view) = &mut self.view {
            view.still = view.window.reduces_motion();
        }
    }

    /// Floats that open go to their places, as when the window is hidden (ADR 0299).
    pub(in crate::app) fn end_motion(&mut self) {
        if let Some(view) = &mut self.view {
            view.cells.motion.end();
        }
    }
}
