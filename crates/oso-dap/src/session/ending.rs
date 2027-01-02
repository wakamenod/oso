//! The processes of a session (ADR 0371): the adapter, which oso started, and what it started; and how
//! they are ended.
//!
//! Must not depend on: the course or the pipes; this only looks, signals and waits.
//!
//! - **Which are the adapter's** is read from the system, from the adapter down, never from a message:
//!   a number that an adapter names is not used. Each is known by its number and when it started, and
//!   both are looked at again before each signal. The system lists them on macOS alone; elsewhere only
//!   the adapter's group is ended.
//! - **A program that the caller started itself,** halted for the adapter to attach to, is none of these. The caller gives its
//!   number, which is its own child's, and it is ended as what the adapter started is, on each system.
//! - **The order:** the adapter gets time to end by itself once its input is closed, then `SIGTERM` to
//!   its group, then `SIGKILL`. What it started, and is still there, gets the same after it.
//! - A debugger puts the program in a group of its own, so the adapter's group does not hold it.

use std::process::ExitStatus;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Carried, Child, Signal, start_and_group, start_time};

use crate::limits::PROCESSES_MAX;

/// How often the end of a process is looked for while waiting for it.
const POLL: Duration = Duration::from_millis(10);

/// How long something not noted has to end in the group of an adapter that ended, or a program whose
/// debugger ended, which takes it along.
const GRACE: Duration = Duration::from_millis(250);

/// The adapter's process and those noted as started by it, shared so that a quit can signal them.
#[derive(Clone, Default)]
pub(super) struct Processes(Arc<Mutex<Known>>);

#[derive(Default)]
struct Known {
    adapter: Option<(Child, Option<Carried>)>,
    others: Vec<Carried>,
    /// oso quits: whatever is started now is ended at once.
    quit: bool,
}

impl Processes {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Holds the adapter, just started.
    pub(super) fn hold(&self, mut adapter: Child) {
        let started = start_time(adapter.id()).ok().flatten();
        let itself = started.map(|at| Carried::new(adapter.id(), at));
        let mut known = self.known();
        if known.quit {
            let _ = adapter.signal_group(Signal::Terminate);
        }
        known.adapter = Some((adapter, itself));
    }

    /// Notes the process `number`, which the caller started itself for the adapter, as one to end with it.
    pub(super) fn add(&self, number: u32) {
        let Some(at) = start_time(number).ok().flatten() else {
            return;
        };
        let itself = Carried::new(number, at);
        let mut known = self.known();
        if known.quit {
            let _ = itself.signal(Signal::Terminate);
        }
        known.others.push(itself);
    }

    /// Whether the adapter runs. A look that fails is no end.
    pub(super) fn runs(&self) -> bool {
        (self.known().adapter.as_mut())
            .is_some_and(|(adapter, _)| !adapter.exited().unwrap_or(false))
    }

    /// Notes the processes that the adapter has started and those these have, at most
    /// [`PROCESSES_MAX`]. Those noted before stay noted while they run.
    pub(super) fn look(&self) {
        let mut known = self.known();
        known.others.retain(|one| one.runs().unwrap_or(true));
        let adapter = known.adapter.as_ref().and_then(|(_, itself)| *itself);
        let mut todo: Vec<Carried> = adapter.into_iter().chain(known.others.clone()).collect();
        while let Some(parent) = todo.pop() {
            for child in parent.children().unwrap_or_default() {
                if known.others.len() == PROCESSES_MAX {
                    return;
                }
                if !known.others.contains(&child) {
                    known.others.push(child);
                    todo.push(child);
                }
            }
        }
    }

    /// Asks the adapter's group, and each process that it started, to end, with no wait, as oso quits and the
    /// session was not over in time.
    pub(super) fn terminate(&self) {
        self.look();
        let mut known = self.known();
        known.quit = true;
        if let Some((adapter, _)) = &mut known.adapter {
            let _ = adapter.signal_group(Signal::Terminate);
        }
        for one in &known.others {
            let _ = one.signal(Signal::Terminate);
        }
    }

    /// Ends the adapter, whose input is closed, and then what it started, each step within `wait`.
    /// Gives how the adapter ended, `None` if that is not known.
    pub(super) fn end(&self, wait: Duration) -> Option<ExitStatus> {
        until(wait, || !self.runs());
        // While it names them still, if it runs.
        self.look();
        // Also to a group whose leader ended: it may have left something there, which gets its time as
        // the leader does. The leader is not waited for yet, so the group's number is still its own.
        if self.group(Signal::Terminate) {
            until(wait, || !self.runs() && !self.in_group());
            thread::sleep(GRACE.min(wait));
        }
        self.group(Signal::Kill);
        let ended = until(wait, || !self.runs());
        // Out of its place first: one that does not end even now is waited for by a thread.
        let adapter = self.known().adapter.take();
        let status = adapter.and_then(|(mut adapter, _)| {
            if ended {
                return adapter.try_wait().ok().flatten();
            }
            let _ =
                (thread::Builder::new().name("oso-debug-k".into())).spawn(move || adapter.wait());
            None
        });
        self.end_others(wait);
        status
    }

    /// Signals the adapter's group; whether anything was there to get it. macOS says no of a group that
    /// holds only the ended adapter, Linux yes.
    fn group(&self, signal: Signal) -> bool {
        let mut known = self.known();
        (known.adapter.as_mut()).is_some_and(|(adapter, _)| adapter.signal_group(signal).is_ok())
    }

    /// Whether a noted process runs in the adapter's group.
    fn in_group(&self) -> bool {
        let known = self.known();
        let Some((adapter, _)) = &known.adapter else {
            return false;
        };
        let itself = |one: &Carried| Some((one.started(), adapter.id()));
        (known.others.iter())
            .any(|one| start_and_group(one.id()).is_ok_and(|found| found == itself(one)))
    }

    fn end_others(&self, wait: Duration) {
        for (signal, before) in [(Signal::Terminate, GRACE.min(wait)), (Signal::Kill, wait)] {
            if until(before, || !self.left()) {
                return;
            }
            for one in &self.known().others {
                let _ = one.signal(signal);
            }
        }
        until(wait, || !self.left());
    }

    /// Whether any noted process runs still. One that the system says nothing of is not signalled
    /// either, so it is not waited for.
    fn left(&self) -> bool {
        let mut known = self.known();
        known.others.retain(|one| one.runs().unwrap_or(false));
        !known.others.is_empty()
    }
}

/// Waits at most `wait` until `done`; whether it is.
pub(super) fn until(wait: Duration, mut done: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        if done() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(POLL);
    }
}
