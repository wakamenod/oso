//! A done word's clock (ADR 0301, as amended): under toasts, a word said by `Editor::done` or
//! `Editor::echo_done` shows for 1.5 s, or until the next key empties the echo area, whichever
//! comes first. The echo area keeps it until that key, so the control socket, the agent channel
//! and `*Messages*` see no change: only the drawing ends early. [`LineClock`] is a notice's clock
//! too, with a while of its own (`app/notice.rs`).
//!
//! Must not depend on: the renderer or the window. [`LineClock`] is told the time, so it is
//! tested with no clock.

use std::time::{Duration, Instant};

use super::App;
use super::flash::EARLY;

/// How long a done word shows.
pub(super) const SHOWN: Duration = Duration::from_millis(1500);

/// How long a line of the echo area has shown, a done word or a notice, if it says one.
#[derive(Debug)]
pub(super) struct LineClock {
    /// How long such a line shows.
    shown: Duration,
    /// Which line of the echo area it is, as `Editor::done_said` or `Editor::notice_said` counts
    /// them, and when it was first seen.
    seen: Option<(u64, Instant)>,
    /// The frame that takes it away has been asked for.
    over: bool,
}

impl LineClock {
    /// The clock of lines that show for `shown`, with none yet.
    pub(super) fn new(shown: Duration) -> Self {
        Self {
            shown,
            seen: None,
            over: false,
        }
    }

    /// Notes `said`, the line the echo area says at `now` as `Editor::done_said` gives it,
    /// or none: a new one shows from `now`, and the same one goes on.
    pub(super) fn see(&mut self, said: Option<u64>, now: Instant) {
        match (said, self.seen) {
            (Some(count), Some((seen, _))) if count == seen => {}
            (said, _) => {
                self.seen = said.map(|count| (count, now));
                self.over = false;
            }
        }
    }

    /// Whether its while is over at `now`, so it is drawn nowhere.
    pub(super) fn is_over(&self, now: Instant) -> bool {
        self.seen
            .is_some_and(|(_, since)| now + EARLY >= since + self.shown)
    }

    /// Whether a frame should be asked for at `now`: once, when its while is over.
    pub(super) fn frame_due(&mut self, now: Instant) -> bool {
        if self.over || !self.is_over(now) {
            return false;
        }
        self.over = true;
        true
    }

    /// When the loop should wake to take it away, while it shows.
    pub(super) fn next_wake(&self) -> Option<Instant> {
        let (_, since) = self.seen.filter(|_| !self.over)?;
        Some(since + self.shown)
    }
}

impl App {
    /// Before the loop waits: notes the done word the echo area says under toasts, and asks for
    /// the frame that takes it away once its while is over.
    pub(super) fn done_word_due(&mut self) {
        let said = (self.configuration.toasts())
            .then(|| self.editor.done_said())
            .flatten();
        let now = Instant::now();
        self.done_word.see(said, now);
        if self.done_word.frame_due(now) {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn a_done_word_shows_for_its_while_and_asks_for_one_frame() {
        let start = Instant::now();
        let mut word = LineClock::new(SHOWN);
        assert_eq!(word.next_wake(), None, "at rest it asks for nothing");
        word.see(Some(1), start);
        assert!(!word.is_over(start + ms(1400)));
        assert_eq!(word.next_wake(), Some(start + ms(1500)));
        assert!(!word.frame_due(start + ms(1400)));
        assert!(
            word.frame_due(start + ms(1500) - EARLY / 2),
            "a wake a little early counts"
        );
        assert!(word.is_over(start + ms(1500)));
        assert!(!word.frame_due(start + ms(1600)), "one frame");
        assert_eq!(word.next_wake(), None);
        word.see(Some(1), start + ms(2000));
        assert!(
            word.is_over(start + ms(2000)),
            "the same word goes on being over"
        );
    }

    #[test]
    fn the_same_word_said_again_shows_again_and_another_line_ends_it() {
        let start = Instant::now();
        let mut word = LineClock::new(SHOWN);
        word.see(Some(1), start);
        assert!(word.frame_due(start + ms(1500)));
        word.see(Some(2), start + ms(1600));
        assert!(!word.is_over(start + ms(1600)), "said again, by its count");
        assert_eq!(word.next_wake(), Some(start + ms(3100)));
        word.see(None, start + ms(1700));
        assert!(!word.is_over(start + ms(5000)));
        assert_eq!(
            word.next_wake(),
            None,
            "the next key or another line ended it"
        );
    }
}
