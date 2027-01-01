//! How long a run has gone on, which the headers say by the second, how long it wrote nothing, and whether
//! its output was looked at once it failed (ADR 0361, step 2e).
//!
//! Must not depend on: how a header draws it.
//!
//! - The loop wakes for it only while a run goes on and oso's window is in sight.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_core::editor::RunState;

use super::App;

/// The next whole second after `now` of what began at `started`.
pub(in crate::app) fn next_second(started: Instant, now: Instant) -> Instant {
    let gone = now.saturating_duration_since(started);
    started + Duration::from_secs(gone.as_secs() + 1)
}

/// When a command wrote last, which its thread notes and the UI thread reads: all that came, also what a
/// reader of a tool's output shows nothing of.
#[derive(Default)]
pub(in crate::app) struct LastWrote(Mutex<Option<Instant>>);

impl LastWrote {
    pub(in crate::app) fn note(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
    }

    pub(in crate::app) fn at(&self) -> Option<Instant> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// How a run that began at `started` and `wrote` last then, if it did, does at `now`.
fn goes(started: Instant, wrote: Option<Instant>, now: Instant) -> RunState {
    let since = |then| now.saturating_duration_since(then).as_secs();
    RunState::Goes {
        seconds: since(started),
        quiet: since(wrote.unwrap_or(started)) / 60,
    }
}

impl App {
    /// Before the loop waits, and before it looks whether a header changed, which asks for the
    /// frame: tells the editor how each run does.
    pub(in crate::app) fn run_states_due(&mut self) {
        let now = Instant::now();
        for run in &self.shells.runs {
            if let Some(of) = &run.compiling {
                let state = goes(of.started, run.shared.wrote.at(), now);
                self.editor.set_run_state(run.buffer, Some(state));
            }
        }
        self.editor.note_runs_seen();
    }

    /// When a header's clock goes on by a second.
    pub(in crate::app) fn run_clock_deadline(&self) -> Option<Instant> {
        if self.watch.out_of_sight() {
            return None;
        }
        let now = Instant::now();
        (self.shells.runs.iter())
            .filter_map(|run| Some(next_second(run.compiling.as_ref()?.started, now)))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_goes_on_at_each_whole_second_of_the_run() {
        let start = Instant::now();
        let after = |ms| next_second(start, start + Duration::from_millis(ms)) - start;
        assert_eq!(after(0), Duration::from_secs(1));
        assert_eq!(after(999), Duration::from_secs(1));
        assert_eq!(after(1000), Duration::from_secs(2));
        assert_eq!(after(61_500), Duration::from_secs(62));
    }

    #[test]
    fn a_run_is_quiet_since_it_wrote_last_or_began() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let state = |seconds, quiet| RunState::Goes { seconds, quiet };
        assert_eq!(goes(start, None, at(59)), state(59, 0));
        assert_eq!(goes(start, None, at(300)), state(300, 5));
        assert_eq!(goes(start, Some(at(290)), at(300)), state(300, 0));
        assert_eq!(goes(start, Some(at(290)), at(650)), state(650, 6));
        // What came since `now` was taken.
        assert_eq!(goes(start, Some(at(301)), at(300)), state(300, 0));
        let wrote = LastWrote::default();
        assert_eq!(wrote.at(), None);
        wrote.note();
        assert!(wrote.at() >= Some(start));
    }
}
