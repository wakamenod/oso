//! Whether all that a tool wrote in a pipe was read, once it has ended (ADR 0343, `flutter run`).
//! What it started may still hold the pipe, so its end may never come, and how long to wait for
//! the reading thread nobody can tell: on a busy computer it may not run for a while.
//!
//! Must not depend on: what the pipe holds, or the process.
//!
//! - All the tool wrote is in the pipe when it ends. So the thread that reads the pipe, woken
//!   then, has read all of it once it finds nothing to read, or has read more than a pipe holds.
//! - It says so itself, after it sent the last piece.

use std::io;
#[cfg(unix)]
use std::time::Duration;

use oso_platform::process::pty::{self, Waker};
#[cfg(unix)]
use oso_platform::process::pty::{Wakeup, wait_readable};

/// More than a pipe holds: 1 MiB is the most that Linux gives one unasked, and macOS gives less.
#[cfg(unix)]
const PIPE_HOLDS: usize = 1024 * 1024;

/// The read end of a pipe.
#[cfg(unix)]
pub(in crate::app::flutter) trait Pipe:
    io::Read + std::os::fd::AsFd + Send + 'static
{
}
#[cfg(unix)]
impl<T: io::Read + std::os::fd::AsFd + Send + 'static> Pipe for T {}
/// The read end of a pipe.
#[cfg(not(unix))]
pub(in crate::app::flutter) trait Pipe: io::Read + Send + 'static {}
#[cfg(not(unix))]
impl<T: io::Read + Send + 'static> Pipe for T {}

/// Tells the reading thread that the tool has ended.
pub(in crate::app::flutter) struct Ender(Waker);

impl Ender {
    pub(in crate::app::flutter) fn tool_ended(&self) {
        // One that cannot be woken has ended, so it told all.
        let _ = self.0.wake();
    }
}

/// What the reading thread knows of the tool's end.
pub(in crate::app::flutter) struct Drain<F: FnOnce()> {
    #[cfg(unix)]
    ended: Wakeup,
    /// How many bytes were read since the tool ended, once it has.
    #[cfg(unix)]
    since: Option<usize>,
    /// Called once all is read.
    drained: Option<F>,
}

impl<F: FnOnce()> Drain<F> {
    pub(super) fn new(drained: F) -> io::Result<(Self, Ender)> {
        let (waker, _ended) = pty::wake_pair()?;
        let drain = Self {
            #[cfg(unix)]
            ended: _ended,
            #[cfg(unix)]
            since: None,
            drained: Some(drained),
        };
        Ok((drain, Ender(waker)))
    }

    /// Says that all was read, if it was not said.
    pub(super) fn tell(&mut self) {
        if let Some(drained) = self.drained.take() {
            drained();
        }
    }

    /// Waits until `from` can be read or has ended, `read` bytes of it being read and sent since
    /// the last time, and tells once all the tool wrote was.
    #[cfg(unix)]
    pub(super) fn before_read(&mut self, from: &impl Pipe, read: usize) {
        if let Some(since) = &mut self.since {
            *since += read;
        }
        while self.drained.is_some() {
            let look = self.since.map(|_| Duration::ZERO);
            let Ok(ready) = wait_readable(from.as_fd(), &self.ended, look) else {
                // Nothing can be told of it, so the run waits for no more.
                return self.tell();
            };
            let told_before = self.since.is_some();
            if ready.woken {
                self.since.get_or_insert(0);
            }
            if self.since.is_some_and(|since| since > PIPE_HOLDS)
                || (told_before && !ready.readable)
            {
                return self.tell();
            }
            if ready.readable {
                return;
            }
        }
    }

    #[cfg(not(unix))]
    pub(super) fn before_read(&mut self, _: &impl Pipe, _: usize) {
        // Flutter's tool is not started there (ADR 0343, Safety).
        self.tell();
    }
}

#[cfg(all(test, unix))]
mod tests;
