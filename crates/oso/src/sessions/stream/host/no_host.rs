//! Why a session that was to have a host starts without one (ADR 0312, section 2), in words for
//! the person: fixed ones, with no path, variable or text of the session's.
//!
//! Must not depend on: `app` or the UI thread; the start thread asks it.
//!
//! - The error itself goes to the log alone: what the system or a spawn says may name a path or
//!   a variable.
//! - A host that ends before its hello says why by its exit status, which is waited for only
//!   once its connection has ended, for [`STATUS_WAIT`] at most.

use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::process::ExitStatusExt as _;
use std::process::ExitStatus;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::ControlStream;
use oso_platform::process::Child;
use oso_session_host::wire::{Claude, FromHost, read_frame};

use super::{lock, since_epoch};

/// How long a host just started has to take its start and say its hello. macOS checks a new host
/// file as it first runs, before any line of the host's: over 10 s have been seen on a busy Mac.
/// So this is longer than `QUIET_PEER`, which bounds what a host already running says.
pub(super) const HELLO_WAIT: Duration = Duration::from_secs(15);
/// How long a host whose connection ended may take to end, for its exit status.
const STATUS_WAIT: Duration = Duration::from_millis(500);
const STATUS_POLL: Duration = Duration::from_millis(5);

/// The exit statuses `oso_session_host::run` documents that say more than that it ended.
const NO_SANDBOX: i32 = 3;
const NOT_STARTED: i32 = 5;
const NO_SIGNATURE: i32 = 8;

/// Why a session has no host although one was meant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoHost {
    /// Its program is not beside oso's, or is no program.
    Missing,
    /// oso has no state directory, which a host is told.
    NoStateDir,
    /// What oso needs to start it was not to be had.
    NotPrepared,
    /// The system did not start it.
    NotSpawned,
    /// It was killed before its hello, as macOS does to a program whose signature it refuses.
    Killed,
    /// It could not read its own signature.
    NoSignature,
    /// It could not enter its sandbox.
    NoSandbox,
    /// It could not make its socket, or start the session's program.
    NotStarted,
    /// It ended before its hello, or closed its connection.
    Gone,
    /// It said nothing in time.
    Late,
    /// It refused the start.
    Refused,
    /// It said something else than a hello.
    Unknown,
    /// What it started had ended by its hello.
    Ended,
}

impl NoHost {
    /// The reason, as the echo area gives it.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Missing => "its program is missing or cannot be run",
            Self::NoStateDir => "oso has no state directory",
            Self::NotPrepared => "oso could not prepare its start",
            Self::NotSpawned => "the system did not start it",
            Self::Killed => "it was killed as it started",
            Self::NoSignature => "it could not read its own signature",
            Self::NoSandbox => "it could not enter its sandbox",
            Self::NotStarted => "it could not make its socket or start the session",
            Self::Gone => "it ended before it answered",
            Self::Late => "it did not answer in time",
            Self::Refused => "it refused the start",
            Self::Unknown => "it gave an answer oso does not know",
            Self::Ended => "what it started ended at once",
        }
    }

    /// With `error`, for the log.
    pub(super) fn with(self, error: io::Error) -> Failed {
        Failed { why: self, error }
    }

    /// What a host that ended with `status` before its hello says by it.
    fn of(status: ExitStatus) -> Self {
        match (status.code(), status.signal()) {
            (Some(NO_SANDBOX), _) => Self::NoSandbox,
            (Some(NOT_STARTED), _) => Self::NotStarted,
            (Some(NO_SIGNATURE), _) => Self::NoSignature,
            // `SIGKILL`.
            (_, Some(9)) => Self::Killed,
            _ => Self::Gone,
        }
    }
}

/// A host that did not start its session. It reads as its error, for the log.
#[derive(Debug)]
pub struct Failed {
    pub why: NoHost,
    pub error: io::Error,
}

impl fmt::Display for Failed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.error.fmt(f)
    }
}

impl From<io::Error> for Failed {
    /// An error on the connection, before the hello.
    fn from(error: io::Error) -> Self {
        let why = match error.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut => NoHost::Late,
            ErrorKind::InvalidData => NoHost::Unknown,
            _ => NoHost::Gone,
        };
        why.with(error)
    }
}

/// A connection every read and write of which ends by one time. The connection's own timeouts
/// bound each call alone, so a frame that goes over in parts would have each of them again.
pub(super) struct Until<'a> {
    connection: &'a mut ControlStream,
    until: Instant,
}

impl<'a> Until<'a> {
    pub(super) fn new(connection: &'a mut ControlStream, until: Instant) -> Self {
        Self { connection, until }
    }

    /// What is left, never zero, which would be no timeout.
    fn left(&self) -> io::Result<Duration> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        Ok(left)
    }
}

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.connection.set_read_timeout(Some(self.left()?))?;
        self.connection.read(buf)
    }
}

impl Write for Until<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.connection.set_write_timeout(Some(self.left()?))?;
        self.connection.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.connection.flush()
    }
}

/// The host's hello: its `claude`'s id and when it started, if it runs.
pub(super) fn hello(from: &mut impl Read) -> Result<(u32, SystemTime), Failed> {
    let body = read_frame(from)?.ok_or_else(|| io::Error::from(ErrorKind::UnexpectedEof))?;
    match FromHost::from_body(&body)? {
        FromHost::Hello(hello) => match hello.claude {
            Claude::Running { pid, started_ns } => Ok((pid, since_epoch(started_ns))),
            Claude::Ended(_) => {
                Err(NoHost::Ended.with(io::Error::other("the host's claude has ended")))
            }
        },
        FromHost::Refused(why) => {
            Err(NoHost::Refused.with(io::Error::other(format!("the host refused: {why:?}"))))
        }
        FromHost::Line(_) | FromHost::Looked(_) => {
            Err(io::Error::from(ErrorKind::InvalidData).into())
        }
    }
}

/// `failed`, told apart by how `host` ended if its connection did.
pub(super) fn told_apart(mut failed: Failed, host: &Mutex<Child>) -> Failed {
    if failed.why != NoHost::Gone {
        return failed;
    }
    for _ in 0..STATUS_WAIT.as_millis() / STATUS_POLL.as_millis() {
        match lock(host).try_wait() {
            Ok(None) => {}
            Ok(Some(status)) => {
                // Logged apart: a refused resume says the error as it is.
                log::warn!("the session's host ended before its hello: {status}");
                failed.why = NoHost::of(status);
                return failed;
            }
            Err(_) => return failed,
        }
        thread::sleep(STATUS_POLL);
    }
    failed
}

#[cfg(test)]
mod tests;
