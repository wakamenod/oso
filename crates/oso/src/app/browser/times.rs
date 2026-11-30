//! How long each call of the browser's pump took (ADR 0206, E4), for the log, in dev builds
//! only, as oso's other timings are: a release build keeps nothing and says nothing.
//!
//! Must not depend on: the engine or the pages; this only counts.

use std::time::Duration;
#[cfg(feature = "dev")]
use std::time::Instant;

/// The key-to-photon budget a call of the pump is held against (ADR 0206, E4), in µs.
#[cfg(feature = "dev")]
const FRAME_BUDGET_US: u32 = 8000;

/// The most calls kept: some minutes of an animated page's work.
#[cfg(feature = "dev")]
const MOST_SAMPLES: usize = 100_000;

/// The calls' times since the last summary.
#[derive(Default)]
pub(super) struct PumpTimes {
    /// Each call's time, in µs.
    #[cfg(feature = "dev")]
    us: Vec<u32>,
    /// When the first of them was made.
    #[cfg(feature = "dev")]
    since: Option<Instant>,
}

impl PumpTimes {
    /// Counts a call that took `took`.
    pub(super) fn record(&mut self, took: Duration) {
        #[cfg(feature = "dev")]
        if self.us.len() < MOST_SAMPLES {
            self.since.get_or_insert_with(Instant::now);
            self.us
                .push(u32::try_from(took.as_micros()).unwrap_or(u32::MAX));
        }
        #[cfg(not(feature = "dev"))]
        let _ = took;
    }

    /// The calls' times so far, for the log, and they are forgotten.
    pub(super) fn summary(&mut self) -> Option<String> {
        #[cfg(feature = "dev")]
        {
            let seconds = self.since.take()?.elapsed().as_secs_f64();
            summary_of(std::mem::take(&mut self.us), seconds)
        }
        #[cfg(not(feature = "dev"))]
        None
    }
}

/// The summary of `samples`, made over `seconds`.
#[cfg(feature = "dev")]
fn summary_of(mut samples: Vec<u32>, seconds: f64) -> Option<String> {
    let last = samples.len().checked_sub(1)?;
    samples.sort_unstable();
    let at = |part: usize| samples[last * part / 100];
    let over = samples.iter().filter(|&&us| us > FRAME_BUDGET_US).count();
    let rate = samples.len() as f64 / seconds.max(0.001);
    Some(format!(
        "the browser's pump: {} calls in {seconds:.0} s ({rate:.0}/s), p50 {} µs, p90 {} µs, p99 {} µs, max {} µs, {over} over {} ms",
        samples.len(),
        at(50),
        at(90),
        at(99),
        samples[last],
        FRAME_BUDGET_US / 1000
    ))
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::summary_of;

    #[test]
    fn the_pump_s_time_is_summed_up() {
        assert_eq!(summary_of(Vec::new(), 1.0), None);
        assert_eq!(
            summary_of((1..=100).rev().chain([9000]).collect(), 10.0).as_deref(),
            Some(
                "the browser's pump: 101 calls in 10 s (10/s), p50 51 µs, p90 91 µs, p99 100 µs, max 9000 µs, 1 over 8 ms"
            )
        );
    }
}
