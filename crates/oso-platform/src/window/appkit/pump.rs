//! A message pump on the main run loop, for an embedded browser that asks to be given time
//! (ADR 0206): its work runs when a thread asks, after the delay it asks for, and at the latest
//! a fallback time after the last run. It knows nothing of the browser: the work is a plain
//! callback.
//!
//! Must not depend on: the view or the delegates. The timer calls back into the state, which
//! runs the work as it gives the handler an event.
//!
//! - The timer and the source are added in the common modes, so the work also runs during a
//!   live resize and while a menu is tracked.
//! - The work never runs inside the handler, nor inside itself, as when it spins a run loop of
//!   its own: a run due then is owed, and comes once the handler or the work returns.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use objc2_core_foundation::{
    CFAbsoluteTimeGetCurrent, CFRetained, CFRunLoop, CFRunLoopSource, CFRunLoopSourceContext,
    CFRunLoopTimer, CFRunLoopTimerContext, kCFRunLoopCommonModes,
};

use super::{Delivery, State};

/// What other threads share with the pump on the main thread.
struct Shared {
    /// The earliest time a thread asked for, not yet seen on the main thread.
    asked: Mutex<Option<Instant>>,
    source: CFRetained<CFRunLoopSource>,
    main: CFRetained<CFRunLoop>,
    /// The pump was stopped: asking does nothing.
    stopped: AtomicBool,
}

// SAFETY: as for `runloop::Wake`: the only Core Foundation calls through a shared `Shared` are
// `CFRunLoopSourceSignal` and `CFRunLoopWakeUp`, made to be called from any thread. The rest
// is behind a mutex or atomic.
unsafe impl Send for Shared {}
// SAFETY: as for `Send`.
unsafe impl Sync for Shared {}

/// Asks the pump on the main thread to run its work, from any thread.
#[derive(Clone)]
pub struct Pump {
    shared: Arc<Shared>,
}

impl Pump {
    /// Asks for the work to run `delay` from now, or sooner if it was asked for sooner. Zero
    /// is as soon as the main run loop goes round. Once the pump is stopped, nothing happens.
    pub fn schedule(&self, delay: Duration) {
        if self.shared.stopped.load(Ordering::Acquire) {
            return;
        }
        // A delay past what an `Instant` holds is never.
        let Some(at) = Instant::now().checked_add(delay) else {
            return;
        };
        {
            let mut asked = self
                .shared
                .asked
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            *asked = Some(asked.map_or(at, |earlier| earlier.min(at)));
        }
        self.shared.source.signal();
        self.shared.main.wake_up();
    }
}

/// When the timer is set for. It only moves earlier until it fires.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Schedule {
    next: Option<Instant>,
}

impl Schedule {
    /// The work is asked for at `at`: the timer's new date, if it moves.
    pub(super) fn ask(&mut self, at: Instant) -> Option<Instant> {
        if self.next.is_some_and(|next| next <= at) {
            return None;
        }
        self.next = Some(at);
        self.next
    }

    /// The timer fired: it is set for nothing.
    pub(super) fn fired(&mut self) {
        self.next = None;
    }

    /// The work ran at `now`: it runs again by `now + fallback` at the latest.
    pub(super) fn ran(&mut self, now: Instant, fallback: Duration) -> Option<Instant> {
        self.ask(now.checked_add(fallback)?)
    }
}

/// What the pump runs.
pub(super) type Work = Box<dyn FnMut(&super::Control)>;

/// The pump's main-thread side: its timer, its source and its work.
pub(super) struct Loop {
    shared: Arc<Shared>,
    timer: CFRetained<CFRunLoopTimer>,
    schedule: Cell<Schedule>,
    pub(super) fallback: Duration,
    /// Out while it runs.
    pub(super) work: Option<Work>,
}

impl Loop {
    /// Adds a pump to the main run loop, calling back into `state`, which lives for the rest
    /// of the process.
    pub(super) fn install(state: &'static State, fallback: Duration, work: Work) -> (Self, Pump) {
        let info = ptr::from_ref(state).cast_mut().cast::<c_void>();
        let main = CFRunLoop::main().expect("a process has a main run loop");
        // SAFETY: `kCFRunLoopCommonModes` is a constant Core Foundation defines.
        let common = unsafe { kCFRunLoopCommonModes };
        let mut source_context = CFRunLoopSourceContext {
            version: 0,
            info,
            retain: None,
            release: None,
            copyDescription: None,
            equal: None,
            hash: None,
            schedule: None,
            cancel: None,
            perform: Some(asked),
        };
        // SAFETY: the context is a valid version-0 context, copied by the call. Its `info` is
        // a `&'static State`, which outlives the source.
        let source = unsafe { CFRunLoopSource::new(None, 0, &mut source_context) }
            .expect("a run loop source can be made");
        main.add_source(Some(&source), common);
        let mut timer_context = CFRunLoopTimerContext {
            version: 0,
            info,
            retain: None,
            release: None,
            copyDescription: None,
        };
        // SAFETY: as for the source; `fired` has the callback's signature. The timer never
        // repeats on its own, nor ends when it fires: its next date is set each time.
        let timer = unsafe {
            CFRunLoopTimer::new(
                None,
                CFAbsoluteTimeGetCurrent() + 1e10,
                f64::MAX,
                0,
                0,
                Some(fired),
                &mut timer_context,
            )
        }
        .expect("a run loop timer can be made");
        main.add_timer(Some(&timer), common);
        let shared = Arc::new(Shared {
            asked: Mutex::new(None),
            source,
            main,
            stopped: AtomicBool::new(false),
        });
        let pump = Pump {
            shared: Arc::clone(&shared),
        };
        let this = Self {
            shared,
            timer,
            schedule: Cell::new(Schedule::default()),
            fallback,
            work: Some(work),
        };
        (this, pump)
    }

    /// Sets the timer for `at`, unless it is set sooner.
    pub(super) fn arm(&self, at: Instant) {
        self.move_timer(|schedule| schedule.ask(at));
    }

    /// The work ran: it runs again within the fallback time.
    pub(super) fn ran(&self) {
        let fallback = self.fallback;
        self.move_timer(|schedule| schedule.ran(Instant::now(), fallback));
    }

    /// Takes what other threads asked for.
    pub(super) fn take_asked(&self) {
        let asked = self
            .shared
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(at) = asked {
            self.arm(at);
        }
    }

    pub(super) fn fired(&self) {
        let mut schedule = self.schedule.get();
        schedule.fired();
        self.schedule.set(schedule);
    }

    fn move_timer(&self, change: impl FnOnce(&mut Schedule) -> Option<Instant>) {
        let mut schedule = self.schedule.get();
        let moved = change(&mut schedule);
        self.schedule.set(schedule);
        if let Some(at) = moved {
            let wait = at.saturating_duration_since(Instant::now());
            self.timer
                .set_next_fire_date(CFAbsoluteTimeGetCurrent() + wait.as_secs_f64());
        }
    }
}

impl Drop for Loop {
    /// Stops the pump: neither the timer nor the source calls back again.
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        self.timer.invalidate();
        self.shared.source.invalidate();
    }
}

/// The state behind a callback's `info`.
///
/// # Safety
///
/// `info` must be the `&'static State` the pump was installed with, and the call must come on
/// the main thread, as `State` is not `Sync`: the pump is added to the main run loop only.
unsafe fn state(info: *mut c_void) -> &'static State {
    // SAFETY: the caller says it is a `&'static State`.
    unsafe { &*info.cast::<State>() }
}

/// Another thread asked for the work.
unsafe extern "C-unwind" fn asked(info: *mut c_void) {
    // SAFETY: `info` is the state the source was made with.
    let state = unsafe { state(info) };
    if let Some(pump) = state.embed.pump.borrow().as_ref() {
        pump.take_asked();
    }
}

/// The work is due.
unsafe extern "C-unwind" fn fired(_timer: *mut CFRunLoopTimer, info: *mut c_void) {
    // SAFETY: `info` is the state the timer was made with.
    let state = unsafe { state(info) };
    if let Some(pump) = state.embed.pump.borrow().as_ref() {
        pump.fired();
    }
    state.deliver(Delivery::Pump);
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::Schedule;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn the_timer_only_moves_earlier_until_it_fires() {
        let now = Instant::now();
        let mut schedule = Schedule::default();
        assert_eq!(schedule.ask(now + 10 * MS), Some(now + 10 * MS));
        assert_eq!(
            schedule.ask(now + 20 * MS),
            None,
            "later waits for the earlier"
        );
        assert_eq!(
            schedule.ask(now + 10 * MS),
            None,
            "the same time moves nothing"
        );
        assert_eq!(schedule.ask(now + 5 * MS), Some(now + 5 * MS));
        schedule.fired();
        assert_eq!(
            schedule.ask(now + 20 * MS),
            Some(now + 20 * MS),
            "after it fires, any time sets it"
        );
    }

    #[test]
    fn after_a_run_the_fallback_comes_unless_something_sooner_was_asked() {
        let now = Instant::now();
        let fallback = Duration::from_secs(1) / 30;
        let mut schedule = Schedule::default();
        assert_eq!(schedule.ran(now, fallback), Some(now + fallback));
        schedule.fired();
        schedule.ask(now + MS);
        assert_eq!(schedule.ran(now, fallback), None, "the sooner one stands");
        schedule.fired();
        assert_eq!(
            schedule.ran(now, Duration::MAX),
            None,
            "past an Instant is never"
        );
    }
}
