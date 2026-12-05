//! How a session ends its server's process (ADR 0138, Lifetime): `SIGTERM` to its group, then
//! `SIGKILL` after the session's exit wait, or after [`GROUP_GRACE`] once it ended, and the
//! process reaped, both before the next run starts.
//!
//! Must not depend on: the run or the pipes; this only signals, waits and reaps.

use std::sync::PoisonError;
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::Signal;

use crate::limits::GROUP_GRACE;

use super::Session;

/// How often the end of a process is looked for while waiting for it.
const POLL: Duration = Duration::from_millis(10);

impl Session {
    /// Sends `signal` to the process's group, if it runs.
    pub(super) fn signal(&self, signal: Signal) {
        if let Some(child) = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            let _ = child.signal_group(signal);
        }
    }

    /// Whether the process has ended, without reaping it.
    pub(super) fn exited(&self) -> bool {
        self.child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            // A look that fails is no end: the process is still signalled and waited for.
            .is_none_or(|child| child.exited().unwrap_or(false))
    }

    /// Ends the process and what it started: `SIGTERM` to its group, then `SIGKILL` to the
    /// group, after the exit wait ([`Waits::exit`](super::super::Waits::exit)) if the process
    /// still runs, or after [`GROUP_GRACE`] once it ended, for what it left there that ignores
    /// `SIGTERM`. Both go before the process is reaped, while its group's number is still its
    /// own. One that does not end even then is reaped by a thread of its own, so that it never
    /// runs unreaped beside the next.
    pub(super) fn end_process(&mut self) {
        self.signal(Signal::Terminate);
        let ended = self.wait_for_end(self.waits.exit);
        if ended {
            thread::sleep(GROUP_GRACE);
        }
        self.signal(Signal::Kill);
        let ended = ended || self.wait_for_end(self.waits.exit);
        let child = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let Some(mut child) = child else {
            return;
        };
        if !ended {
            self.reporter
                .log("did not end after SIGKILL; it is reaped when it does".into());
            let reaper = thread::Builder::new()
                .name(format!("oso-lsp-{}-k", self.start.number))
                .spawn(move || {
                    let _ = child.wait();
                });
            if reaper.is_err() {
                self.reporter.log("no thread could wait for it".into());
            }
            return;
        }
        match child.try_wait() {
            Ok(Some(status)) => self.reporter.log(format!("ended: {status}")),
            Ok(None) => self.reporter.log("its end is not known".into()),
            Err(error) => self.reporter.log(format!("its end is not known: {error}")),
        }
    }

    /// Waits up to `wait` for the process to end; whether it did.
    fn wait_for_end(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        loop {
            if self.exited() {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            thread::sleep(POLL);
        }
    }
}
