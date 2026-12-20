//! When the words for what sessions do are said in `*Spaces*` (ADR 0306, "At the right edge, as
//! amended"): the spinner's tick makes the list again with them, so they wake nothing more; with
//! the spinner off, a changed word makes it again, while the pane is in sight.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Which words there are, and how long each stays, is `sessions::native::doing::word`'s to say. While a
//! jump or the person's region holds the list, the words wait with its clock.

use std::time::Instant;

use crate::app::App;

impl App {
    /// When a word that waits for the one before it is due, where no tick draws it.
    pub(super) fn doing_deadline(&self) -> Option<Instant> {
        if !self.words_drawn_alone() || self.sessions_clock_held() {
            return None;
        }
        self.hosting.natives.words_due()
    }

    /// Says what each session does at `now`, and has the list made again for it where no tick
    /// does: as for its ages, so that no candidate is made again.
    pub(super) fn tell_doing(&mut self, now: Instant) {
        if self.sessions_clock_held() {
            return;
        }
        if self.hosting.natives.settle_words(now) && self.words_drawn_alone() && !self.watch.stale {
            self.watch.stale = true;
            self.watch.aging = true;
        }
    }

    /// Whether a changed word is drawn with no tick of the spinner: it is off, and the pane in
    /// sight.
    fn words_drawn_alone(&self) -> bool {
        !self.watch.clock().spins() && !self.watch.out_of_sight() && self.sessions_list_shown()
    }
}
