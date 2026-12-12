//! Sending a signal to a process or a group, by its ID, on Unix: for a child of this process
//! (`unix`) and for one handed over at `oso-restart` (`carried`, ADR 0281).
//!
//! Must not depend on: `control` or `text`. Which process an ID names is the caller's to judge.

use std::io;

use super::Signal;

/// Sends `signal` to `target`, a process ID, or a group's as a negative one. Which process or
/// group the number names, and that it is not every process (`-1`) or this one's group (`0`), is
/// the caller's to judge.
pub(super) fn send(target: libc::pid_t, signal: Signal) -> io::Result<()> {
    if target == 0 || target == -1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "no signal goes to this process's group or to every process",
        ));
    }
    let number = match signal {
        Signal::Interrupt => libc::SIGINT,
        Signal::Terminate => libc::SIGTERM,
        Signal::Kill => libc::SIGKILL,
    };
    // SAFETY: `kill` takes and returns plain numbers; it reads and writes no memory of ours.
    if unsafe { libc::kill(target, number) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
