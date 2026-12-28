//! How long a run has gone on, which the headers say by the second, and whether its output was
//! looked at once it failed (ADR 0361, step 2e).
//!
//! Must not depend on: how a header draws it.
//!
//! - The loop wakes for it only while a run goes on and oso's window is in sight.

use std::time::{Duration, Instant};

use oso_core::editor::RunState;

use super::App;

/// The next whole second after `now` of what began at `started`.
pub(in crate::app) fn next_second(started: Instant, now: Instant) -> Instant {
    let gone = now.saturating_duration_since(started);
    started + Duration::from_secs(gone.as_secs() + 1)
}

impl App {
    /// Before the loop waits, and before it looks whether a header changed, which asks for the
    /// frame: tells the editor how each run does.
    pub(in crate::app) fn run_states_due(&mut self) {
        let now = Instant::now();
        for run in &self.shells.runs {
            if let Some(of) = &run.compiling {
                let seconds = now.saturating_duration_since(of.started).as_secs();
                (self.editor).set_run_state(run.buffer, Some(RunState::Goes { seconds }));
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
}
