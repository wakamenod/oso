//! A native session's stream paused for `oso-restart` (ADR 0281, section 2), shared by its
//! threads: where the pause stands, and the copies of its pipes for the instance that takes
//! over.
//!
//! Must not depend on: the threads' reading or writing; they say here where they are.
//!
//! - The writer goes first: it writes what waited before the pause was asked, then stops, so
//!   that a process whose standard output is full is never left unread while its input waits.
//!   Then it wakes the readers, which stop: the error reader at once, the reader after a whole
//!   line, once the error reader has.
//! - Each thread that stops copies its pipe here, for the export. It keeps its own: the instance
//!   going closes them by exiting, and one that stays goes on with them.
//! - A resume lets each thread go on where it stopped, and drops the copies not taken. Each pause
//!   has a number, so that a thread stopped for one that was resumed never takes the next for
//!   its own.
//! - Once the stream ends, as it stops or its process has, every thread stopped goes on, and no
//!   pause is taken.

use std::fs::File;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use oso_platform::process::pty::Waker;

use super::NotSent;

/// The copies of a paused stream's pipes, for the instance that takes it over, or the pipes an
/// instance adopts.
#[derive(Debug)]
pub struct Pipes {
    pub stdin: File,
    pub stdout: File,
    pub stderr: File,
}

/// Where a stream's pause stands.
#[derive(Debug)]
pub(super) struct Pausing {
    state: Mutex<State>,
    changed: Condvar,
    /// The reader's and the error reader's; none off Unix, where their reads wait for the pipe.
    wakers: Vec<Waker>,
}

#[derive(Debug, Default)]
struct State {
    /// The last pause asked's number.
    pause: u64,
    asked: bool,
    ending: bool,
    /// Which threads stopped for it, the writer, the error reader and the reader, with the copy
    /// of each one's pipe.
    writer: Option<Option<File>>,
    err: Option<Option<File>>,
    reader: Option<Option<File>>,
}

impl State {
    fn stop(&mut self) {
        self.asked = false;
        self.writer = None;
        self.err = None;
        self.reader = None;
    }

    /// Whether the readers are to stop for pause `pause`: the writer has.
    fn readers_asked(&self, pause: u64) -> bool {
        self.asked && self.pause == pause && self.writer.is_some()
    }
}

impl Pausing {
    pub(super) fn new(wakers: Vec<Waker>) -> Self {
        Self {
            state: Mutex::default(),
            changed: Condvar::new(),
            wakers,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits while `held` holds of the state.
    fn wait_while<'a>(
        &self,
        state: MutexGuard<'a, State>,
        held: impl FnMut(&mut State) -> bool,
    ) -> MutexGuard<'a, State> {
        (self.changed.wait_while(state, held)).unwrap_or_else(PoisonError::into_inner)
    }

    fn wake(&self) {
        for waker in &self.wakers {
            let _ = waker.wake();
        }
    }

    /// Asks for a pause: its number, for the writer's queue, or `None` if one is asked already.
    /// Refused once the stream ends.
    pub(super) fn ask(&self) -> Result<Option<u64>, NotSent> {
        let mut state = self.lock();
        if state.ending {
            return Err(NotSent::Closed);
        }
        if state.asked {
            return Ok(None);
        }
        state.asked = true;
        state.pause += 1;
        Ok(Some(state.pause))
    }

    /// Lets every thread go on, and drops the copies not taken.
    pub(super) fn resume(&self) {
        self.lock().stop();
        self.changed.notify_all();
    }

    /// The stream ends: every thread stopped goes on, and no pause is taken again.
    pub(super) fn end(&self) {
        let mut state = self.lock();
        state.ending = true;
        state.stop();
        drop(state);
        self.changed.notify_all();
        self.wake();
    }

    /// The copies of the pipes, once every thread has stopped; once.
    pub(super) fn take(&self) -> Option<Pipes> {
        let mut state = self.lock();
        if !state.asked {
            return None;
        }
        let (Some(Some(_)), Some(Some(_)), Some(Some(_))) =
            (&state.writer, &state.err, &state.reader)
        else {
            return None;
        };
        let take = |pipe: &mut Option<Option<File>>| pipe.as_mut().and_then(Option::take);
        Some(Pipes {
            stdin: take(&mut state.writer)?,
            stdout: take(&mut state.reader)?,
            stderr: take(&mut state.err)?,
        })
    }

    /// The writer has written what waited before pause `pause`, and gives a copy of its pipe:
    /// it waits there until the pause is resumed, unless it was already.
    pub(super) fn writer_at(&self, pause: u64, stdin: Option<File>) {
        let mut state = self.lock();
        if !state.asked || state.pause != pause {
            return;
        }
        state.writer = Some(stdin);
        self.changed.notify_all();
        self.wake();
        drop(self.wait_while(state, |state| state.asked && state.pause == pause));
    }

    /// The pause the readers are to stop for, if any: the writer has stopped for it.
    pub(super) fn readers_asked(&self) -> Option<u64> {
        let state = self.lock();
        state.readers_asked(state.pause).then_some(state.pause)
    }

    /// The error reader stops for pause `pause`, giving a copy of its pipe, until it is resumed.
    pub(super) fn err_at(&self, pause: u64, stderr: Option<File>) {
        let mut state = self.lock();
        if !state.readers_asked(pause) {
            return;
        }
        state.err = Some(stderr);
        self.changed.notify_all();
        drop(self.wait_while(state, |state| state.asked && state.pause == pause));
    }

    /// The reader stops for pause `pause` after a whole line, once the error reader has,
    /// giving a copy of its pipe; `paused` then says so, after every event before it, and the
    /// reader waits until the pause is resumed.
    pub(super) fn reader_at(&self, pause: u64, stdout: Option<File>, paused: impl FnOnce()) {
        let state = self.lock();
        let mut state = self.wait_while(state, |state| {
            state.readers_asked(pause) && state.err.is_none()
        });
        if !state.readers_asked(pause) {
            return;
        }
        state.reader = Some(stdout);
        drop(state);
        paused();
        let state = self.lock();
        drop(self.wait_while(state, |state| state.asked && state.pause == pause));
    }

    /// The error reader, its pipe ended, waits until a pause asks it to stop, or the stream
    /// ends: whether it ended.
    pub(super) fn idle(&self) -> bool {
        let state = self.lock();
        let state = self.wait_while(state, |state| {
            !(state.ending || (state.readers_asked(state.pause) && state.err.is_none()))
        });
        state.ending
    }
}
