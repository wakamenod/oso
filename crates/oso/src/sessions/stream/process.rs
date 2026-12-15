//! The process behind a native session's stream: a child this instance started, one the
//! instance before it started and handed over at `oso-restart` (ADR 0281), or one a host this
//! instance started runs (ADR 0312, step 3b).
//!
//! Must not depend on: the stream's threads; they ask this how to signal it and when it ended.
//!
//! - A child is signalled, looked at and reaped through [`Child`].
//! - A carried process is no child of this one, so it cannot be reaped and says no status. It
//!   is signalled through [`Carried`], which checks that it still started when it did just
//!   before each signal, and signals its group only while it leads it. Once its output ends,
//!   it is looked at every [`EXIT_POLL`] until it has gone; nothing of what is left of its group
//!   is signalled then, as the group's id can no longer be told from a later one.
//! - A hosted one is the host's child: the host signals it as asked, says its end with its
//!   status, and reaps it (`host.rs`).

use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Carried, Child, Signal};

/// How long what is left of an ended child's group has after `SIGTERM`.
const GROUP_WAIT: Duration = Duration::from_millis(200);
/// How often a process that closed its output is looked at until it ends.
pub(super) const EXIT_POLL: Duration = Duration::from_millis(20);

/// A native session's process.
#[derive(Debug)]
pub(super) enum Process {
    Child(Mutex<Child>),
    #[cfg_attr(not(unix), allow(dead_code, reason = "oso-restart runs on Unix only"))]
    Carried(Carried),
    #[cfg(unix)]
    Hosted(super::host::Hosted),
}

impl Process {
    pub(super) fn id(&self) -> u32 {
        match self {
            Self::Child(child) => lock(child).id(),
            Self::Carried(carried) => carried.id(),
            #[cfg(unix)]
            Self::Hosted(hosted) => hosted.id(),
        }
    }

    /// Whether a host runs it.
    pub(super) fn hosted(&self) -> bool {
        #[cfg(unix)]
        return matches!(self, Self::Hosted(_));
        #[cfg(not(unix))]
        return false;
    }

    /// Its host's process ID, if a host runs it (ADR 0312, step 6b).
    #[cfg(unix)]
    pub(super) fn host_id(&self) -> Option<u32> {
        match self {
            Self::Hosted(hosted) => Some(hosted.host_id()),
            Self::Child(_) | Self::Carried(_) => None,
        }
    }

    /// Whether its host ended with no end of its `claude`'s said (ADR 0312, section 9).
    pub(super) fn host_crashed(&self) -> bool {
        #[cfg(unix)]
        if let Self::Hosted(hosted) = self {
            return hosted.crashed();
        }
        false
    }

    /// Keeps `blob` in its host for the next oso, if a host runs it (ADR 0312, step 4a).
    pub(super) fn keep_in_host(&self, blob: Vec<u8>) {
        #[cfg(unix)]
        if let Self::Hosted(hosted) = self {
            hosted.keep(blob);
        }
        #[cfg(not(unix))]
        let _ = blob;
    }

    /// Lets its host go, if a host runs it: the host keeps `claude` for the next oso to attach
    /// (ADR 0312, step 5).
    pub(super) fn detach(&self) {
        #[cfg(unix)]
        if let Self::Hosted(hosted) = self {
            hosted.detach();
        }
    }

    /// Interrupts the process alone with `SIGINT`.
    pub(super) fn interrupt(&self) {
        let _ = match self {
            Self::Child(child) => lock(child).interrupt(),
            Self::Carried(carried) => carried.signal(Signal::Interrupt),
            #[cfg(unix)]
            Self::Hosted(hosted) => {
                hosted.signal(Signal::Interrupt, false);
                Ok(())
            }
        };
    }

    /// Sends `signal` to the process's group, while it runs.
    pub(super) fn signal_group(&self, signal: Signal) {
        let _ = match self {
            Self::Child(child) => lock(child).signal_group(signal),
            Self::Carried(carried) => carried.signal_group(signal),
            #[cfg(unix)]
            Self::Hosted(hosted) => {
                hosted.signal(signal, true);
                Ok(())
            }
        };
    }

    /// Whether the process has ended, looked at without reaping it. One that cannot be looked
    /// at has.
    pub(super) fn exited(&self) -> bool {
        match self {
            Self::Child(child) => lock(child).exited().unwrap_or(true),
            Self::Carried(carried) => !matches!(carried.runs(), Ok(true)),
            #[cfg(unix)]
            Self::Hosted(hosted) => hosted.exited(),
        }
    }

    /// Kills the process's group at once, and the process if it leads none.
    pub(super) fn kill(&self) {
        match self {
            Self::Child(child) => {
                let mut child = lock(child);
                let _ = child.signal_group(Signal::Kill);
                let _ = child.kill();
            }
            Self::Carried(carried) => {
                if carried.signal_group(Signal::Kill).is_err() {
                    let _ = carried.signal(Signal::Kill);
                }
            }
            // The host ends it, as a stop does, then itself (ADR 0312, step 3, question 3).
            #[cfg(unix)]
            Self::Hosted(hosted) => hosted.kill(),
        }
    }

    /// Kills the process as [`Process::kill`] does, and reaps a child: nothing will read it.
    pub(super) fn abandon(&self) {
        self.kill();
        if let Self::Child(child) = self {
            let _ = lock(child).wait();
        }
    }

    /// Waits until the process has ended, once its output has. A child's group is then sent
    /// `SIGTERM`, then `SIGKILL`, and the child reaped, which `reaped` notes; a carried process is
    /// looked at until it has gone. Its status, if it exited and was this one's child.
    pub(super) fn ended(&self, reaped: &AtomicBool) -> Option<i32> {
        while !self.exited() {
            thread::sleep(EXIT_POLL);
        }
        let Self::Child(child) = self else {
            reaped.store(true, Ordering::Release);
            #[cfg(unix)]
            if let Self::Hosted(hosted) = self {
                return hosted.status();
            }
            return None;
        };
        // What its tools left running goes with it, as a terminal's would with its hang-up.
        let _ = lock(child).signal_group(Signal::Terminate);
        thread::sleep(GROUP_WAIT);
        let mut child = lock(child);
        let _ = child.signal_group(Signal::Kill);
        reaped.store(true, Ordering::Release);
        child.wait().ok().and_then(|status| status.code())
    }

    /// Whether the process ended within `wait`, looked at without reaping it.
    pub(super) fn ended_within(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        loop {
            if self.exited() {
                return true;
            }
            if Instant::now() >= until {
                return false;
            }
            thread::sleep(EXIT_POLL);
        }
    }
}

fn lock(child: &Mutex<Child>) -> MutexGuard<'_, Child> {
    child.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Kills `child`'s group and reaps it.
pub(super) fn end(child: &mut Child) {
    let _ = child.signal_group(Signal::Kill);
    let _ = child.kill();
    let _ = child.wait();
}

/// A child's pipe as a file, read and written as the pipes handed over are.
#[cfg(unix)]
pub(super) fn file(pipe: impl Into<std::os::fd::OwnedFd>) -> File {
    File::from(pipe.into())
}

/// A child's pipe as a file, read and written as on Unix.
#[cfg(not(unix))]
pub(super) fn file(pipe: impl Into<std::os::windows::io::OwnedHandle>) -> File {
    File::from(pipe.into())
}
