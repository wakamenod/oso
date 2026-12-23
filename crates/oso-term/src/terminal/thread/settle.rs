//! How long a snapshot waits for a program's output to settle (ADR 0120, Q4 as amended): a
//! program that clears a line and draws it again in two writes would otherwise often be shown
//! between them. Output that comes just after input waits for nothing, so typing echoes at
//! once.
//!
//! Must not depend on: the PTY or the engine; the thread tells it what it read and queued.

use std::time::Instant;

use crate::limits::Waits;

/// The output no snapshot has shown yet, and the input it may answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Settle {
    /// When the first and the last output came that no snapshot shows yet.
    unshown: Option<(Instant, Instant)>,
    /// When input was last queued, until output comes.
    input: Option<Instant>,
    /// Some of the output unshown was the first after input: it waits for nothing.
    at_once: bool,
}

impl Settle {
    /// Input for the program was queued at `now`.
    pub(super) fn input(&mut self, now: Instant) {
        self.input = Some(now);
    }

    /// Output was read at `now`.
    pub(super) fn output(&mut self, now: Instant, waits: &Waits) {
        let first = self.unshown.map_or(now, |(first, _)| first);
        self.unshown = Some((first, now));
        if let Some(input) = self.input.take() {
            self.at_once |= now.saturating_duration_since(input) < waits.after_input;
        }
    }

    /// A snapshot went, with all the output read so far.
    pub(super) fn published(&mut self) {
        self.unshown = None;
        self.at_once = false;
    }

    /// When the output unshown is settled: `quiet` after the last of it, at most `most` after
    /// the first. `None` when nothing waits at `now`.
    pub(super) fn due(&self, now: Instant, waits: &Waits) -> Option<Instant> {
        let (first, last) = self.unshown.filter(|_| !self.at_once)?;
        let due = (last + waits.quiet).min(first + waits.most);
        (due > now).then_some(due)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::limits::WAITS;

    /// `micros` after `t0`.
    fn at(t0: Instant, micros: u64) -> Instant {
        t0 + Duration::from_micros(micros)
    }

    #[test]
    fn output_waits_until_it_was_quiet_and_nothing_else_waits() {
        let t0 = Instant::now();
        let mut settle = Settle::default();
        assert_eq!(settle.due(t0, &WAITS), None);
        settle.output(t0, &WAITS);
        assert_eq!(settle.due(t0, &WAITS), Some(at(t0, 1000)));
        // The frame after the cleared line starts the quiet again.
        settle.output(at(t0, 900), &WAITS);
        assert_eq!(settle.due(at(t0, 1000), &WAITS), Some(at(t0, 1900)));
        assert_eq!(settle.due(at(t0, 1900), &WAITS), None);
        settle.published();
        assert_eq!(settle.due(at(t0, 1900), &WAITS), None);
    }

    #[test]
    fn output_that_never_goes_quiet_waits_no_longer_than_the_most() {
        let t0 = Instant::now();
        let mut settle = Settle::default();
        for micros in (0..4000).step_by(500) {
            settle.output(at(t0, micros), &WAITS);
            assert!(settle.due(at(t0, micros), &WAITS) <= Some(at(t0, 4000)));
            assert!(settle.due(at(t0, micros), &WAITS).is_some());
        }
        assert_eq!(settle.due(at(t0, 4000), &WAITS), None);
        // The next snapshot's output has a wait of its own.
        settle.published();
        settle.output(at(t0, 4100), &WAITS);
        assert_eq!(settle.due(at(t0, 4100), &WAITS), Some(at(t0, 5100)));
    }

    #[test]
    fn the_first_output_after_input_goes_at_once_and_the_next_waits() {
        let t0 = Instant::now();
        let mut settle = Settle::default();
        settle.input(t0);
        settle.output(at(t0, 49_000), &WAITS);
        assert_eq!(settle.due(at(t0, 49_000), &WAITS), None);
        // Until it is shown, more output does not hold it back.
        settle.output(at(t0, 49_100), &WAITS);
        assert_eq!(settle.due(at(t0, 49_100), &WAITS), None);
        settle.published();
        settle.output(at(t0, 49_200), &WAITS);
        assert!(settle.due(at(t0, 49_200), &WAITS).is_some());
    }

    #[test]
    fn output_long_after_input_waits() {
        let t0 = Instant::now();
        let mut settle = Settle::default();
        settle.input(t0);
        settle.output(at(t0, 50_000), &WAITS);
        assert!(settle.due(at(t0, 50_000), &WAITS).is_some());
    }

    #[test]
    fn input_alone_does_not_let_output_read_before_it_go() {
        let t0 = Instant::now();
        let mut settle = Settle::default();
        settle.output(t0, &WAITS);
        settle.input(at(t0, 100));
        assert!(settle.due(at(t0, 200), &WAITS).is_some());
    }
}
