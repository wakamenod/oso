//! How long each call of the browser's pump took (ADR 0206, E4), for the log, in dev builds
//! only, as oso's other timings are: a release build keeps nothing and says nothing. Calls are
//! counted apart by why they came: CEF asked for one at that time, or the pump's fallback ran
//! it with nothing asked (B2).
//!
//! Must not depend on: the engine or the pages; this only counts.

#[cfg(feature = "dev")]
use std::sync::Arc;
#[cfg(feature = "dev")]
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
#[cfg(feature = "dev")]
use std::time::Instant;

/// The key-to-photon budget a call of the pump is held against (ADR 0206, E4), in µs.
#[cfg(feature = "dev")]
const FRAME_BUDGET_US: u32 = 8000;

/// The most calls kept: some minutes of an animated page's work.
#[cfg(feature = "dev")]
const MOST_SAMPLES: usize = 100_000;

/// How early a call may come and still be the one CEF asked for, in µs: the pump's timer is
/// not exact.
#[cfg(feature = "dev")]
const EARLY_US: u64 = 1000;

/// When CEF last asked for a call, shared with the threads that ask.
#[derive(Clone)]
#[cfg_attr(not(feature = "dev"), derive(Default))]
pub(super) struct Asks {
    /// The earliest time asked for, in µs after `base`; `u64::MAX` for none.
    #[cfg(feature = "dev")]
    due: Arc<(Instant, AtomicU64)>,
}

impl Asks {
    /// CEF asked for a call after `delay`.
    pub(super) fn asked(&self, delay: Duration) {
        #[cfg(feature = "dev")]
        {
            let (base, due) = &*self.due;
            let at = base.elapsed().saturating_add(delay).as_micros();
            due.fetch_min(u64::try_from(at).unwrap_or(u64::MAX), Ordering::Relaxed);
        }
        #[cfg(not(feature = "dev"))]
        let _ = delay;
    }

    /// Whether a call now is one CEF asked for, which it then no longer waits for.
    #[cfg(feature = "dev")]
    fn take_due(&self) -> bool {
        let (base, due) = &*self.due;
        let now = u64::try_from(base.elapsed().as_micros()).unwrap_or(u64::MAX);
        let asked = due.load(Ordering::Relaxed);
        if asked > now.saturating_add(EARLY_US) {
            return false;
        }
        // One asked for later meanwhile is kept for its own call.
        let _ = due.compare_exchange(asked, u64::MAX, Ordering::Relaxed, Ordering::Relaxed);
        true
    }
}

#[cfg(feature = "dev")]
impl Default for Asks {
    fn default() -> Self {
        Self {
            due: Arc::new((Instant::now(), AtomicU64::new(u64::MAX))),
        }
    }
}

/// The calls' times since the last summary.
#[derive(Default)]
pub(super) struct PumpTimes {
    /// When CEF asked for calls.
    pub(super) asks: Asks,
    /// Each call's time, in µs, of calls CEF asked for, and of the fallback's.
    #[cfg(feature = "dev")]
    us: [Vec<u32>; 2],
    /// When the first of them was made.
    #[cfg(feature = "dev")]
    since: Option<Instant>,
}

/// Why a call came, as an index of [`PumpTimes::us`].
#[cfg(feature = "dev")]
const ASKED: usize = 0;
#[cfg(feature = "dev")]
const FALLBACK: usize = 1;

/// Why a call of the pump came, as [`PumpTimes::starting`] found.
pub(super) struct Call {
    #[cfg(feature = "dev")]
    kind: usize,
}

impl PumpTimes {
    /// A call starts: why it came.
    pub(super) fn starting(&self) -> Call {
        Call {
            #[cfg(feature = "dev")]
            kind: if self.asks.take_due() {
                ASKED
            } else {
                FALLBACK
            },
        }
    }

    /// Counts `call`, which took `took`.
    pub(super) fn record(&mut self, call: &Call, took: Duration) {
        #[cfg(feature = "dev")]
        if self.us.iter().map(Vec::len).sum::<usize>() < MOST_SAMPLES {
            self.since.get_or_insert_with(Instant::now);
            self.us[call.kind].push(u32::try_from(took.as_micros()).unwrap_or(u32::MAX));
        }
        #[cfg(not(feature = "dev"))]
        let _ = (call, took);
    }

    /// The calls' times so far, for the log, and they are forgotten.
    pub(super) fn summary(&mut self) -> Option<String> {
        #[cfg(feature = "dev")]
        {
            let seconds = self.since.take()?.elapsed().as_secs_f64();
            let [asked, fallback] = std::mem::take(&mut self.us);
            let part = |name: &str, samples| {
                summary_of(samples, seconds).map_or_else(
                    || format!("{name}: none"),
                    |summary| format!("{name}: {summary}"),
                )
            };
            Some(format!(
                "the browser's pump: {}; {}",
                part("asked", asked),
                part("fallback", fallback)
            ))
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
        "{} calls in {seconds:.0} s ({rate:.0}/s), p50 {} µs, p90 {} µs, p99 {} µs, max {} µs, {over} over {} ms",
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
    use std::time::Duration;

    use super::{ASKED, Asks, FALLBACK, PumpTimes, summary_of};

    #[test]
    fn the_pump_s_time_is_summed_up() {
        assert_eq!(summary_of(Vec::new(), 1.0), None);
        assert_eq!(
            summary_of((1..=100).rev().chain([9000]).collect(), 10.0).as_deref(),
            Some(
                "101 calls in 10 s (10/s), p50 51 µs, p90 91 µs, p99 100 µs, max 9000 µs, 1 over 8 ms"
            )
        );
    }

    #[test]
    fn a_call_is_asked_for_once_it_is_due_and_once_only() {
        let asks = Asks::default();
        let times = PumpTimes {
            asks: asks.clone(),
            ..PumpTimes::default()
        };
        assert_eq!(times.starting().kind, FALLBACK);
        asks.asked(Duration::from_secs(60));
        assert_eq!(times.starting().kind, FALLBACK);
        asks.asked(Duration::ZERO);
        assert_eq!(times.starting().kind, ASKED);
        assert_eq!(times.starting().kind, FALLBACK);
    }

    #[test]
    fn calls_are_counted_by_why_they_came() {
        let mut times = PumpTimes::default();
        times.asks.asked(Duration::ZERO);
        let asked = times.starting();
        times.record(&asked, Duration::from_micros(10));
        let fallback = times.starting();
        times.record(&fallback, Duration::from_millis(10));
        let summary = times.summary().unwrap();
        assert!(
            summary.starts_with("the browser's pump: asked: 1 calls"),
            "{summary}"
        );
        assert!(summary.contains("; fallback: 1 calls"), "{summary}");
        assert!(summary.ends_with("max 10000 µs, 1 over 8 ms"), "{summary}");
        assert_eq!(times.summary(), None);
    }
}
