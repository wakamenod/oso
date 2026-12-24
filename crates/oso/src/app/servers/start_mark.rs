//! When the letters of `lsp` light up in turn in the selected window's header, while a language
//! server starts (ADR 0354): which one at an instant, and when the next is due, only while a
//! header in sight says it.
//!
//! Must not depend on: servers or how a header is drawn; the instants come from the caller.

use std::time::{Duration, Instant};

use oso_core::buffer::ServerMark;

use crate::app::App;
use crate::sessions::spinner::FRAME;

/// A start this short lights nothing, so that a quick one does not flicker.
const QUIET: Duration = Duration::from_millis(250);
/// How long a letter is lit: three of the spinner's frames.
const STEP: Duration = FRAME.saturating_mul(3);
/// A start this long goes on at a calmer pace.
const CALM: Duration = Duration::from_secs(10);
/// How long a letter is lit from then on.
const CALM_STEP: Duration = Duration::from_secs(1);
/// `lsp`'s letters.
const LETTERS: u128 = 3;

/// The steps from [`QUIET`] to [`CALM`], the last cut short.
const STEPS_TO_CALM: u128 = (CALM.as_millis() - QUIET.as_millis()).div_ceil(STEP.as_millis());

/// The letter lit `gone` after a start was first seen, if any, and after how long since then
/// that changes.
fn step(gone: Duration) -> (Option<usize>, Duration) {
    let after = |from: Duration, step: Duration| {
        let steps = (gone - from).as_millis() / step.as_millis();
        let next = u32::try_from(steps + 1).unwrap_or(u32::MAX);
        (steps, from + step.saturating_mul(next))
    };
    if gone < QUIET {
        return (None, QUIET);
    }
    let (steps, next) = if gone < CALM {
        let (steps, next) = after(QUIET, STEP);
        (steps, next.min(CALM))
    } else {
        let (steps, next) = after(CALM, CALM_STEP);
        (STEPS_TO_CALM + steps, next)
    };
    (usize::try_from(steps % LETTERS).ok(), next)
}

/// The clock of the letters.
#[derive(Debug, Default)]
pub(in crate::app) struct StartMark {
    /// When the start was first seen in the selected window.
    since: Option<Instant>,
    /// When the next letter lights up, while a header in sight says that a server starts.
    due: Option<Instant>,
}

impl StartMark {
    /// Before a frame at `now`, with whether the selected window's server `starts`: the letter
    /// that is lit.
    fn lit(&mut self, starts: bool, now: Instant) -> Option<usize> {
        if !starts {
            *self = Self::default();
            return None;
        }
        let since = *self.since.get_or_insert(now);
        step(now.saturating_duration_since(since)).0
    }

    /// After a frame at `now`, with whether a header in it `says` that a server starts: only
    /// then is the next letter due.
    fn drawn(&mut self, says: bool, now: Instant) {
        self.due = (self.since.filter(|_| says))
            .map(|since| since + step(now.saturating_duration_since(since)).1);
    }

    /// Whether a letter was due by `now`, told once.
    fn take_due(&mut self, now: Instant) -> bool {
        self.due.take_if(|due| now >= *due).is_some()
    }
}

impl App {
    /// Before a frame: the letter of `lsp` that is lit in the selected window's header. None is
    /// while marks stand still (`[sessions] spinner = false`).
    pub(in crate::app) fn light_start(&mut self) -> Option<usize> {
        let shown = self.editor.buffer(self.editor.window().buffer());
        let starts = shown.is_some_and(|buffer| buffer.server() == Some(ServerMark::Starting));
        let turns = self.watch.clock().spins();
        self.servers.start_mark.lit(starts && turns, Instant::now())
    }

    /// After a frame, with whether one of its headers `says` that a server starts: the next
    /// letter is due if one does and oso's window is in sight.
    pub(in crate::app) fn start_drawn(&mut self, says: bool) {
        let says = says && !self.watch.out_of_sight();
        self.servers.start_mark.drawn(says, Instant::now());
    }

    /// When the next letter lights up.
    pub(in crate::app) fn start_mark_deadline(&self) -> Option<Instant> {
        self.servers.start_mark.due
    }

    /// The next letter lights up, once its time came: the header is drawn again, once.
    pub(in crate::app) fn start_mark_due(&mut self) {
        if self.servers.start_mark.take_due(Instant::now()) {
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> (Option<usize>, u128) {
        let (lit, next) = step(Duration::from_millis(millis));
        (lit, next.as_millis())
    }

    #[test]
    fn the_letters_light_up_in_turn_and_calm_down_after_ten_seconds() {
        assert_eq!(at(0), (None, 250), "a quick start lights nothing");
        assert_eq!(at(249), (None, 250));
        assert_eq!(at(250), (Some(0), 625));
        assert_eq!(at(625), (Some(1), 1000));
        assert_eq!(at(1000), (Some(2), 1375));
        assert_eq!(at(1375), (Some(0), 1750));
        // The last step before the calm pace is cut short, and the next letter follows it.
        assert_eq!(at(9999), (Some(1), 10_000));
        assert_eq!(at(10_000), (Some(2), 11_000));
        assert_eq!(at(11_000), (Some(0), 12_000));
        assert_eq!(at(600_500), (Some(1), 601_000), "minutes on");
    }

    /// A start wakes oso 27 times in its first ten seconds, then once a second.
    #[test]
    fn a_long_start_wakes_few_times() {
        let wakes = |from: u64, to: u64| {
            let (mut at, mut wakes) = (Duration::from_millis(from), 0);
            while at < Duration::from_millis(to) {
                at = step(at).1;
                wakes += 1;
            }
            wakes
        };
        assert_eq!(wakes(0, 10_000), 27);
        assert_eq!(wakes(10_000, 20_000), 10);
    }

    /// The next letter is always due later than now, however late the frame was, so that no
    /// deadline of the letters is past when the loop is told of it.
    #[test]
    fn the_next_letter_is_never_due_already() {
        for millis in 0..30_000 {
            let gone = Duration::from_millis(millis);
            let next = step(gone).1;
            assert!(
                next > gone && next - gone <= CALM_STEP,
                "{gone:?}: {next:?}"
            );
        }
    }

    #[test]
    fn nothing_is_due_once_the_server_runs_or_no_header_says_that_it_starts() {
        let t = Instant::now();
        let mut mark = StartMark::default();
        assert_eq!(mark.lit(false, t), None);
        mark.drawn(false, t);
        assert_eq!(mark.due, None, "none starts");

        assert_eq!(mark.lit(true, t), None);
        mark.drawn(true, t);
        assert_eq!(mark.due, Some(t + QUIET));
        assert!(!mark.take_due(t));
        let later = t + QUIET;
        assert!(mark.take_due(later));
        assert!(!mark.take_due(later), "asked once");

        assert_eq!(mark.lit(true, later), Some(0));
        // A prompt is open, or oso is out of sight: no wake, and the start is as old as it was.
        mark.drawn(false, later);
        assert_eq!(mark.due, None);
        let back = t + CALM;
        assert_eq!(mark.lit(true, back), Some(2));
        mark.drawn(true, back);
        assert_eq!(mark.due, Some(back + CALM_STEP));

        // The server runs: nothing is due, whatever the header says.
        assert_eq!(mark.lit(false, back), None);
        mark.drawn(true, back);
        assert_eq!(mark.due, None);
    }
}
