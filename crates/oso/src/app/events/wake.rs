//! When the event loop wakes with no event: at the earliest of the times its parts wait for (ADR
//! 0097).
//!
//! Must not depend on: what a part does once its time came. A new time adds a line here.

use std::time::Instant;

use super::super::App;
use super::super::shell::Loop;

/// The earliest of `deadlines`, or none.
fn earliest(deadlines: impl IntoIterator<Item = Option<Instant>>) -> Option<Instant> {
    deadlines.into_iter().flatten().min()
}

impl App {
    /// Sets when the event loop wakes with no event: the earliest of the deadlines it is told
    /// to wake for, or never (ADR 0097). The only place that sets it, as `wake_at` holds one
    /// deadline and a second caller would cancel the first's. The agent channel's opens
    /// wake it through an event of their own.
    pub(in crate::app) fn set_wake(&self, event_loop: &Loop<'_>) {
        // A frame owed while the frame gate is shut (ADR 0258).
        let frame = self
            .view
            .as_ref()
            .and_then(|view| view.window.pace_frames());
        let deadlines = [
            frame,
            self.leaving.next_wake(),
            self.tangle_exit_deadline(),
            self.clipboard_exit_deadline(),
            self.flash.next_wake(),
            self.done_word.next_wake(),
            self.notice.next_wake(),
            self.run_clock_deadline(),
            self.debugger_clock_deadline(),
            self.jump_timer.next_wake(),
            self.key_list_timer.next_wake(),
            self.diagnostic_at_point_deadline(),
            self.going_on_deadline(),
            self.xrefs_deadline(),
            self.completion_deadline(),
            self.inlay_hints_deadline(),
            self.save_format_deadline(),
            self.code_actions_deadline(),
            self.reload_deadline(),
            self.quiet_walk_deadline(),
            self.slice_deadline(),
            self.hidden_terminals_deadline(),
            self.sessions_deadline(),
            self.review_layout_deadline(),
            self.image_refit_deadline(),
            self.image_frame_deadline(),
            self.preview_deadline(),
            #[cfg(target_os = "macos")]
            self.devices_deadline(),
            self.review_watch_deadline(),
            self.review_ask_deadline(),
            self.add_dirs_deadline(),
            self.handover_deadline(),
            self.idle_quit.next_wake(),
            self.restart_wait_deadline(),
            self.held_starts_deadline(),
            self.wakes_deadline(),
            self.start_mark_deadline(),
            self.opencode_deadline(),
            self.hosting.natives.restart_resumes_deadline(),
            self.dictation_watch_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.browser_start_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.browser_install_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.theme_font_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.update_mark_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.page_shots_deadline(),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            self.page_calls_deadline(),
        ];
        match earliest(deadlines) {
            Some(deadline) => event_loop.wake_at(deadline),
            None => event_loop.sleep_when_idle(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::earliest;

    #[test]
    fn the_wake_is_the_earliest_deadline_or_none() {
        let now = std::time::Instant::now();
        let later = now + std::time::Duration::from_secs(1);
        assert_eq!(earliest([Some(later), None, Some(now)]), Some(now));
        assert_eq!(earliest([None, Some(later)]), Some(later));
        assert_eq!(earliest([None, None]), None);
    }
}
