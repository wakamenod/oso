//! Taking `SIGTERM` from its default end, for a process that must end what it started first: a
//! native session's host ends its `claude` as a stop does when launchd or a person sends it
//! `SIGTERM` (ADR 0312, section 5). `SIGHUP` and `SIGINT` are taken too, and ignored: a host
//! has no terminal.
//!
//! Must not depend on: `control` or `text`, or what the process does once asked to end.
//!
//! The three signals are blocked in the calling thread, which every thread it starts after
//! inherits, and [`Termination::wait`] takes them with `sigwait`: no handler runs, and nothing
//! is global. A child is not touched: `posix_spawn` starts each with no signal blocked and
//! every signal's default (`process/unix.rs`).

use std::io;
use std::mem::MaybeUninit;

/// `SIGTERM`, `SIGHUP` and `SIGINT`, taken by [`take_termination`].
pub struct Termination {
    set: libc::sigset_t,
}

impl std::fmt::Debug for Termination {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Termination")
    }
}

/// Takes `SIGTERM`, `SIGHUP` and `SIGINT` from their default ends, in the calling thread and
/// every thread it starts after. Call it before starting any thread: a thread started before
/// would still end the process at `SIGTERM`.
///
/// # Errors
///
/// What the system said when blocking them.
pub fn take_termination() -> io::Result<Termination> {
    let mut set = MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: `sigemptyset` fills `set`, a local, before `sigaddset` and `assume_init` read it;
    // `pthread_sigmask` reads it and writes no old mask. Each takes plain numbers otherwise.
    let (set, blocked) = unsafe {
        libc::sigemptyset(set.as_mut_ptr());
        for signal in [libc::SIGTERM, libc::SIGHUP, libc::SIGINT] {
            libc::sigaddset(set.as_mut_ptr(), signal);
        }
        let set = set.assume_init();
        let blocked = libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, std::ptr::null_mut());
        (set, blocked)
    };
    if blocked == 0 {
        Ok(Termination { set })
    } else {
        Err(io::Error::from_raw_os_error(blocked))
    }
}

impl Termination {
    /// Waits until `SIGTERM` comes. `SIGHUP` and `SIGINT` are taken and ignored. Only one
    /// thread should wait.
    ///
    /// # Errors
    ///
    /// What the system said, if waiting failed.
    pub fn wait(&self) -> io::Result<()> {
        loop {
            let mut signal = 0;
            // SAFETY: `self.set` is a filled signal set and `signal` a local the call writes.
            let failed = unsafe { libc::sigwait(&raw const self.set, &raw mut signal) };
            if failed != 0 {
                return Err(io::Error::from_raw_os_error(failed));
            }
            if signal == libc::SIGTERM {
                return Ok(());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::take_termination;

    /// The signals go to this test's own thread, which alone blocks them, so no other thread of
    /// the test binary is touched.
    #[test]
    fn a_hang_up_is_ignored_and_a_termination_ends_the_wait() {
        let termination = take_termination().unwrap();
        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
            // SAFETY: `pthread_kill` takes this thread's handle and a signal number, both plain
            // values; the signal is blocked here, so it waits until taken below.
            let sent = unsafe { libc::pthread_kill(libc::pthread_self(), signal) };
            assert_eq!(sent, 0);
        }
        termination.wait().unwrap();
        // Nothing is left pending: a wait would take only a new signal.
        let mut pending = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        // SAFETY: `sigpending` fills `pending`, a local, before `sigismember` reads it.
        let left = unsafe {
            libc::sigpending(pending.as_mut_ptr());
            let pending = pending.assume_init();
            [libc::SIGHUP, libc::SIGINT, libc::SIGTERM]
                .map(|signal| libc::sigismember(&raw const pending, signal))
        };
        assert_eq!(left, [0, 0, 0]);
    }
}
