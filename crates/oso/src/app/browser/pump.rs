//! The pump's work, and its fallback while a page is open (ADR 0206, B2): CEF does not ask for
//! every call its work needs (with no fallback, a page stopped a few seconds after its load), so
//! the pump runs again within a fallback time after each call, asked or not. The time is 1/30
//! s, as cefclient's, while the browser is busy: CEF asked for a call at once since the last
//! one (as it is asked whenever oso gives it work through `Cef`), a page loads or opens, CEF
//! told oso something, or the person's key, wheel or button came, which may go to a page's own
//! view; it stays busy for a quarter of a second after the last of these. While it is quiet,
//! the time doubles after each call, up to 1 s, so a page that shows and does nothing costs a
//! few calls a second, not thirty. Other events of oso's, a terminal's output or a redraw, do
//! not make it busy.
//!
//! Must not depend on: what the pages show; this calls CEF, takes out the views of the pages it
//! closes, and chooses when to call again.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::Engine;

/// The fallback while the browser is busy, as cefclient's.
const SHORTEST: Duration = Duration::from_millis(1000 / 30);
/// The longest it grows to while the browser is quiet: the most a call CEF should have asked
/// for, and did not, waits.
const LONGEST: Duration = Duration::from_secs(1);

/// Whether CEF was asked for a call at once since the last call, shared with the threads that
/// ask. Apart from `times::Asks`, which counts the calls in dev builds only.
#[derive(Clone, Default)]
pub(super) struct WorkNow(Arc<AtomicBool>);

impl WorkNow {
    /// CEF asked for a call after `delay`: none means it has work now.
    pub(super) fn asked(&self, delay: Duration) {
        if delay.is_zero() {
            self.0.store(true, Ordering::Relaxed);
        }
    }

    fn take(&self) -> bool {
        self.0.swap(false, Ordering::Relaxed)
    }
}

/// How long the browser stays busy after the last sign of work: a few short calls, for work
/// that needs more than one.
const BUSY_FOR: Duration = Duration::from_millis(250);

/// The fallback time, as the browser is busy or quiet.
pub(super) struct Fallback {
    wait: Duration,
    /// CEF's asking, from the threads it asks on.
    work_now: WorkNow,
    /// Until when the browser counts as busy, from the last sign of work.
    busy_until: Option<Instant>,
}

impl Default for Fallback {
    fn default() -> Self {
        Self {
            wait: SHORTEST,
            work_now: WorkNow::default(),
            busy_until: None,
        }
    }
}

impl Fallback {
    /// What the threads that ask for calls are given, to say when one is asked at once.
    pub(super) fn work_now(&self) -> WorkNow {
        self.work_now.clone()
    }

    /// A call ended at `now`, with a page `loading` or not: how long the pump may wait for the
    /// next. Short while busy, then doubling after each call.
    fn after_call(&mut self, now: Instant, loading: bool) -> Duration {
        if self.work_now.take() || loading {
            self.busy_until = now.checked_add(BUSY_FOR);
        }
        self.wait = if self.busy_until.is_some_and(|until| now < until) {
            SHORTEST
        } else {
            self.wait.saturating_mul(2).min(LONGEST)
        };
        self.wait
    }

    /// The browser is busy at `now`: the next call comes within [`SHORTEST`], which it returns.
    fn nudge(&mut self, now: Instant) -> Duration {
        self.busy_until = now.checked_add(BUSY_FOR);
        self.wait = SHORTEST;
        SHORTEST
    }
}

impl Engine {
    /// The pump's work: lets CEF work, then takes out the views of pages that close.
    pub(super) fn work(&mut self) {
        let Some(cef) = &self.cef else {
            return;
        };
        let call = self.times.starting();
        let started = Instant::now();
        cef.do_work();
        self.times.record(&call, started.elapsed());
        self.take_out_closing();
        self.keep_going();
    }

    /// While a page is open, the pump runs again within the fallback time even if CEF asks
    /// nothing, short while a page loads or CEF has work, longer while it is quiet; with none,
    /// only when CEF asks: a call can hold the main thread 10 ms (B2).
    fn keep_going(&mut self) {
        let open = self.pages.iter().any(|page| page.id.is_some());
        let loading = (self.pages.iter()).any(|page| page.id.is_some() && page.loading.is_some());
        let wait = self.fallback.after_call(Instant::now(), loading);
        if let Some(pump) = self.pump.as_ref().filter(|_| open) {
            pump.schedule(wait);
        }
    }

    /// The browser is busy: a page opened, CEF told oso something, or the person's input came.
    /// While a page is open, the pump runs again within the short fallback time.
    pub(super) fn nudge(&mut self) {
        let open = self.pages.iter().any(|page| page.id.is_some());
        let wait = self.fallback.nudge(Instant::now());
        if let Some(pump) = self.pump.as_ref().filter(|_| open) {
            pump.schedule(wait);
        }
    }

    /// Drops the views of the pages CEF closes, which takes them out of the window: their
    /// `OnBeforeClose` follows (E1).
    fn take_out_closing(&mut self) {
        let Some(cef) = &self.cef else {
            return;
        };
        for closing in cef.closing() {
            self.take_out(closing);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{BUSY_FOR, Fallback, LONGEST, SHORTEST};

    const MS: Duration = Duration::from_millis(1);

    /// The fallback's times after calls at `at`, each so many ms after `start`.
    fn calls(fallback: &mut Fallback, start: Instant, at: &[u64]) -> Vec<Duration> {
        at.iter()
            .map(|&ms| fallback.after_call(start + Duration::from_millis(ms), false))
            .collect()
    }

    #[test]
    fn the_fallback_doubles_while_quiet_up_to_a_second() {
        let mut fallback = Fallback::default();
        let times = calls(
            &mut fallback,
            Instant::now(),
            &[0, 66, 200, 460, 990, 2000, 3000],
        );
        assert_eq!(
            times,
            [
                66 * MS,
                132 * MS,
                264 * MS,
                528 * MS,
                LONGEST,
                LONGEST,
                LONGEST
            ]
        );
    }

    #[test]
    fn work_asked_at_once_a_load_or_a_nudge_keep_it_short_for_a_while() {
        let start = Instant::now();
        let mut fallback = Fallback::default();
        calls(&mut fallback, start, &[0, 100, 300, 600, 1200]);
        fallback.work_now.asked(Duration::ZERO);
        assert_eq!(fallback.after_call(start + 2000 * MS, false), SHORTEST);
        // Short until BUSY_FOR has passed, with nothing more asked; then doubling.
        let busy_end = 2000 + u64::try_from(BUSY_FOR.as_millis()).unwrap();
        assert_eq!(
            calls(
                &mut fallback,
                start,
                &[2033, busy_end - 1, busy_end, busy_end + 70]
            ),
            [SHORTEST, SHORTEST, SHORTEST * 2, SHORTEST * 4]
        );
        assert_eq!(fallback.after_call(start + 5000 * MS, true), SHORTEST);
        calls(&mut fallback, start, &[6000, 7000, 8000, 9000]);
        assert_eq!(fallback.nudge(start + 10_000 * MS), SHORTEST);
        assert_eq!(fallback.after_call(start + 10_033 * MS, false), SHORTEST);
        assert_eq!(
            fallback.after_call(start + 11_000 * MS, false),
            SHORTEST * 2
        );
    }

    #[test]
    fn a_call_asked_for_later_is_no_sign_of_work() {
        let mut fallback = Fallback::default();
        fallback.work_now.asked(Duration::from_millis(5));
        assert_eq!(fallback.after_call(Instant::now(), false), SHORTEST * 2);
    }
}
