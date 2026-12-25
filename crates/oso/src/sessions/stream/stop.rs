//! How a native session's process is stopped: at once, after a word that has to be read first
//! (ADR 0181), or, on opencode, after its turn is cancelled (ADR 0341, section 4), which oso's own
//! exit does for all of them at once ([`cancel_turns`]).
//!
//! Must not depend on: `app`, `dispatch` or the UI; nothing here waits on the caller's thread, but
//! [`cancel_turns`], for an exit alone.
//!
//! - Only the process this stream runs is signalled, by [`Process`], which sends nothing once it
//!   was reaped or has gone: its id may be another's by then.

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_platform::process::Signal;

use super::process::EXIT_POLL;
use super::{STOP_WAIT, Stream, TELL_WAIT, named};
use crate::sessions::driver::request::Request;

/// How long a prompt has for its answer once its turn was cancelled for a stop or oso's exit.
pub const CANCEL_WAIT: Duration = Duration::from_secs(1);
/// How often [`cancel_turns`] looks whether they were answered.
const CANCEL_POLL: Duration = Duration::from_millis(5);

/// As oso exits: cancels the turn of each of `streams` on opencode whose prompt waits for its answer, then
/// waits on this thread until every one was answered or its process ended, at most [`CANCEL_WAIT`] for all
/// together. Only a cancel ends a shell command that opencode runs before its process goes; the caller
/// kills the processes next, answered or not. With no such turn it does nothing.
pub fn cancel_turns<'a>(streams: impl IntoIterator<Item = &'a Stream>) {
    cancel_turns_within(streams, CANCEL_WAIT);
}

/// As [`cancel_turns`], waiting at most `wait`.
pub(super) fn cancel_turns_within<'a>(
    streams: impl IntoIterator<Item = &'a Stream>,
    wait: Duration,
) {
    let mut left: Vec<&Stream> = (streams.into_iter())
        .filter(|stream| stream.cancel_turn())
        .collect();
    let until = Instant::now() + wait;
    loop {
        left.retain(|stream| stream.talk.prompted() && !stream.process.exited());
        if left.is_empty() {
            return;
        }
        if Instant::now() >= until {
            let n = left.len();
            return log::warn!("{n} opencode sessions did not answer a cancel in {wait:?}");
        }
        std::thread::sleep(CANCEL_POLL);
    }
}

impl Stream {
    /// Stops the process at the person's word: its input closes and its group is sent
    /// `SIGTERM` at once, then `SIGKILL` after [`STOP_WAIT`] if it has not ended, on a thread of
    /// its own.
    pub fn stop(&self) {
        self.close_input();
        self.process.signal_group(Signal::Terminate);
        let process = Arc::clone(&self.process);
        let stopping = named("oso-native-stop", move || {
            if !process.ended_within(STOP_WAIT) {
                process.signal_group(Signal::Kill);
            }
        });
        if stopping.is_err() {
            self.kill();
        }
    }

    /// Stops the process as [`Stream::stop`] does, but first gives what waits for its input,
    /// which closes, [`TELL_WAIT`] to be read and the process to end by itself: that Remote
    /// Control is off, written to one that is idle (ADR 0181). A later stop does not wait.
    pub fn stop_told(&self) {
        self.close_input();
        let process = Arc::clone(&self.process);
        let stopping = named("oso-native-stop", move || {
            // A process reaped or gone meanwhile is sent nothing.
            for (wait, signal) in [(TELL_WAIT, Signal::Terminate), (STOP_WAIT, Signal::Kill)] {
                if process.ended_within(wait) {
                    return;
                }
                process.signal_group(signal);
            }
        });
        if stopping.is_err() {
            self.kill();
        }
    }

    /// Stops the process as [`Stream::stop`] does, but on opencode, while a prompt waits for its
    /// answer, first cancels the turn and leaves the input open until the answer comes, at most
    /// [`CANCEL_WAIT`]: a shell command it runs could live on otherwise. No message goes from here
    /// on. A later stop does not wait.
    pub fn stop_turn(&self) {
        if !self.cancel_turn() {
            return self.stop();
        }
        let (talk, process) = (self.talk.clone(), Arc::clone(&self.process));
        let (input, pausing) = (self.input.replies(), Arc::clone(&self.pausing));
        let stopping = named("oso-native-stop", move || {
            let until = Instant::now() + CANCEL_WAIT;
            while talk.prompted() && Instant::now() < until {
                if process.ended_within(EXIT_POLL) {
                    break;
                }
            }
            input.close();
            pausing.end();
            process.signal_group(Signal::Terminate);
            if !process.ended_within(STOP_WAIT) {
                process.signal_group(Signal::Kill);
            }
        });
        if stopping.is_err() {
            self.kill();
        }
    }

    /// Lets no more message go to opencode, and hands the cancel of its turn to the writer. Whether a
    /// prompt waited for its answer and the cancel has a place: never on Claude Code.
    fn cancel_turn(&self) -> bool {
        let _ = self.word(false);
        // The number is Claude's; a cancel has none.
        self.talk.prompted() && self.request(0, Request::Interrupt).is_ok()
    }
}
