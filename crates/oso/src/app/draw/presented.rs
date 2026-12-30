//! What follows a frame: the window told that one was presented, and the next one asked for, by
//! the renderer, by a status that would read differently, or by a float that moves (ADR 0299);
//! and what ends that motion or turns it off.
//!
//! Must not depend on: how a frame is built.

use std::time::Instant;

use oso_render::Redraw;

use super::tiled::tiled_status;
use super::{App, View, echo, statuses_into};

/// How a frame ended.
pub(super) struct Ended {
    /// It was presented; only a dev build's timings ask.
    #[cfg(feature = "dev")]
    pub(super) presented: bool,
    /// One was shown by now, this or an earlier one.
    pub(super) any_shown: bool,
    /// It was shown, with every glyph, at the size it was laid out for.
    pub(super) whole: bool,
}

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
    /// What follows a frame begun and handed to the renderer at `starts`, which ended as `result` says.
    pub(super) fn frame_ended<E: std::fmt::Display>(
        &mut self,
        result: Result<Redraw, E>,
        starts: (Instant, Instant),
        ended: &Ended,
    ) {
        match result {
            Ok(redraw) => {
                let Some(view) = &self.view else {
                    return;
                };
                view.redraw_if(redraw);
                #[cfg(feature = "dev")]
                if ended.presented {
                    let times = view.render_state.last_frame_times();
                    (self.timings).frame_spans(super::dev::frame_spans(starts, times));
                    let complete = redraw == Redraw::NotNeeded;
                    let withheld = self.editor.shows_secret();
                    self.timings.session_marks(self.watch.needs_input());
                    self.timings.frame_presented(complete, withheld);
                }
                // A frame skipped while the window is hidden draws nothing yet.
                if !ended.any_shown {
                    return;
                }
                self.note_first_frame();
                log::trace!("frame drawn in {:?}", starts.0.elapsed());
                self.note_first_screens();
            }
            // Not fatal: the frame is skipped and the next one retries.
            Err(e) => log::error!("render error: {e}"),
        }
        self.what_waits_was_drawn(ended.whole);
        self.take_thumbs_seen();
        self.what_turns_was_drawn();
        // Pages' views: hidden under a float (ADR 0206, B3c), and their dress (ADR 0313).
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        self.take_covered_pages();
    }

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
