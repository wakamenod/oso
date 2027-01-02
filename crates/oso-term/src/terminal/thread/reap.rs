//! The end of a terminal's child: its status, its number until then, and a thread for one that outlives its terminal.
//!
//! Must not depend on: the UI thread's state.

use std::process::ExitStatus;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use oso_platform::process::Child;

use super::super::halted::HELD_MAX;
use super::Running;

/// How often, and for how long, a child is looked for after the PTY ended.
const REAP_EVERY: Duration = Duration::from_millis(50);
const REAP_FOR: Duration = Duration::from_secs(2);

impl Running<'_> {
    /// Ends the child if a debugger was still to have it: nobody else would. Its number stays its own until the hold is let
    /// go.
    pub(super) fn ends_held(&mut self) {
        if self.halts
            && !self.channels.shared.hold.is_let_go()
            && let Some(child) = &mut self.child
        {
            let _ = child.kill();
            self.channels.shared.hold.wait(HELD_MAX);
        }
    }

    /// The child's exit status, if it exits within `REAP_FOR`. One that outlives its
    /// terminal is left to a thread of its own, so that no zombie stays.
    pub(super) fn reap(&mut self) -> Option<ExitStatus> {
        let mut child = self.child.take()?;
        if self.halts {
            self.channels.shared.hold.wait(HELD_MAX);
        }
        // Before the reap, after which the id may be another process's.
        self.channels.shared.pid.store(0, Ordering::Release);
        let since = Instant::now();
        while since.elapsed() < REAP_FOR {
            match child.try_wait() {
                Ok(Some(status)) => return Some(status),
                Ok(None) => std::thread::sleep(REAP_EVERY),
                Err(_) => return None,
            }
        }
        reap_later(child);
        None
    }
}

pub(super) fn reap_later(mut child: Child) {
    let spawned = std::thread::Builder::new()
        .name("oso-terminal-reaper".into())
        .spawn(move || child.wait());
    if spawned.is_err() {
        log::warn!("a terminal's child could not be reaped");
    }
}
