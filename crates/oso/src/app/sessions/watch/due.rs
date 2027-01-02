//! The sessions' timers: when the next is due, and what each does as the event loop is about to wait.
//!
//! Must not depend on: how a frame is drawn, key presses, or the worker's thread.

use std::time::Instant;

use crate::app::App;

impl App {
    /// When a session's moment comes next: a screen change that waited for the feed's pace,
    /// a notice, of what waits or of another state, a blink of the marks or of the sign of what waits, or
    /// the person's look at a session.
    pub(in crate::app) fn sessions_deadline(&self) -> Option<Instant> {
        [
            self.watch.feed.due(),
            self.watch.attention.due(),
            self.watch.unanswered.due(),
            self.watch.ringer.due(),
            self.watch.sign_blink.due(),
            self.watch.seen.due(),
            self.notices_deadline(),
            self.sessions_clock_due(),
            self.doing_deadline(),
            self.natives_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Before the event loop waits: does what is due for sessions.
    pub(in crate::app) fn sessions_due(&mut self) {
        let now = Instant::now();
        if self.watch.feed.due().is_some_and(|due| now >= due) {
            self.feed_sessions();
        }
        // What waits comes first: another state's notice then waits for it.
        self.tell_unanswered(now);
        self.ring(now);
        if self.watch.attention.due().is_some_and(|due| now >= due) {
            self.tell_attention(now);
        }
        if self.watch.seen.due().is_some_and(|due| now >= due) {
            self.session_seen();
        }
        self.look_at_notices(now);
        self.tick_sessions(now);
        self.tell_doing(now);
        self.natives_due(now);
        self.refresh_sessions();
        self.show_waits(now);
    }
}
