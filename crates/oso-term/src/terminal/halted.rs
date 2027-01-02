//! A terminal whose program is left halted before its first instruction, for a debugger that attaches to it (ADR 0371),
//! and the hold on that program's number until it has.
//!
//! Must not depend on: what attaches to it, or how.
//!
//! - **The number stays the program's own** while the hold is there: the terminal's thread does not ask for the program's
//!   end before, so the system gives the number to no other process, also if the program is ended meanwhile.
//! - The hold has a bound, [`HELD_MAX`] after the program's end, so that nobody keeps a dead one for good.
//! - **A program that is still held when its terminal is let go is ended,** by a hang-up and then by `SIGKILL`: most
//!   likely it has run nothing, and nobody else would set it going.

use std::io;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

use super::{Shared, Start, Terminal};
use crate::limits;

/// How long a program that ended is kept for a hold that nobody lets go.
#[cfg(any(unix, test))]
pub(super) const HELD_MAX: Duration = Duration::from_secs(60);

/// Whether the hold on a number was let go, and who waits for that.
#[derive(Default)]
pub(super) struct Hold {
    let_go: Mutex<bool>,
    changed: Condvar,
}

impl Hold {
    #[cfg(unix)]
    pub(super) fn is_let_go(&self) -> bool {
        *self.let_go.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits until it is let go, at most `within`.
    #[cfg(unix)]
    pub(super) fn wait(&self, within: Duration) {
        let let_go = self.let_go.lock().unwrap_or_else(PoisonError::into_inner);
        let waited = (self.changed).wait_timeout_while(let_go, within, |let_go| !*let_go);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
    }
}

/// As long as this is there, the number of the terminal's program is no other process's. To be dropped once the debugger has the
/// program, or will not have it.
pub struct HeldNumber(Arc<Shared>);

impl Drop for HeldNumber {
    fn drop(&mut self) {
        let hold = &self.0.hold;
        *hold.let_go.lock().unwrap_or_else(PoisonError::into_inner) = true;
        hold.changed.notify_all();
    }
}

impl std::fmt::Debug for HeldNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeldNumber")
    }
}

impl Terminal {
    /// As [`Terminal::start`], with the program left halted before its first instruction, and its number held.
    /// [`Terminal::wait_started`] gives the number once the program is there. Where the system cannot start a program so, which
    /// is everywhere but on macOS, the terminal ends with `End::Failed`.
    ///
    /// # Errors
    ///
    /// As [`Terminal::start`].
    pub fn start_halted(
        start: Start,
        wake: Box<dyn Fn() + Send>,
    ) -> io::Result<(Terminal, HeldNumber)> {
        let terminal = Terminal::start_waiting(start, wake, limits::WAITS, true)?;
        let held = HeldNumber(Arc::clone(&terminal.shared));
        Ok((terminal, held))
    }
}
