//! `oso-native-read` and `oso-native-err`: a native session's standard output read in lines
//! into events, and the end of its standard error kept (ADR 0165), each stopped for a pause
//! (ADR 0281).
//!
//! Must not depend on: the UI thread; what is read goes to the batcher.
//!
//! - Each waits for its pipe with a wakeup, as a terminal's reader does, so that a pause
//!   reaches one that waits. Off Unix a read waits for the pipe, and a pause for the next
//!   output.
//! - The reader stops between lines, never part way through one, and hands on what it read
//!   past the last whole line (`rest`). A line too long to read, which it skips, it reads to
//!   its end first, as its bytes are gone.
//! - An adopted stream's reader reads the `rest` it was given before its pipe.

use std::fs::File;
use std::io::{self, Read};
use std::sync::Mutex;
use std::sync::PoisonError;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;

use oso_platform::process::pty::Wakeup;

use super::kept::Kept;
use super::pause::Pausing;
use super::process::Process;
use super::{MAX_ERR, Requested};
use crate::sessions::driver::Driver;
use crate::sessions::driver::event::ask::Request;
use crate::sessions::driver::event::{Event, MAX_LINE};

/// How much is read from standard output at a time, at most.
const CHUNK: usize = 64 << 10;

/// What the reader gives the batcher.
pub(super) enum Item {
    Event(Event),
    /// A call's request, handed on at once after the events before it.
    Asked(Box<Requested>),
    /// The stream paused, with what was read past its last whole line, and the CLI's lines
    /// kept.
    Paused(Vec<u8>, Box<Kept>),
    Ended {
        status: Option<i32>,
        stderr: String,
    },
    /// Every item before this one came of the host's log up to this line, which is acked once
    /// they were handed on (ADR 0312, step 3b).
    #[cfg_attr(not(unix), allow(dead_code, reason = "hosts run on Unix only"))]
    Seen(u64),
}

/// What the reader hands on of `event`, read from process `pid`: a call's request with what it
/// shows made here.
pub(super) fn item(event: Event, pid: u32) -> Item {
    match event {
        Event::Request(request) => match *request {
            Request::Asked(asked) => Item::Asked(Box::new(Requested::of(asked, pid))),
            other => Item::Event(Event::Request(Box::new(other))),
        },
        event => Item::Event(event),
    }
}

/// A pipe, and the wakeup that ends a wait for it: none off Unix, where a read waits for the
/// pipe.
pub(super) struct Waiting {
    pub(super) pipe: File,
    pub(super) wakeup: Option<Wakeup>,
}

impl Waiting {
    /// Waits until the pipe can be read or has ended, or the wakeup is woken: whether it can.
    fn ready(&self) -> io::Result<bool> {
        let Some(wakeup) = &self.wakeup else {
            return Ok(true);
        };
        #[cfg(unix)]
        {
            use std::os::fd::AsFd;
            let ready = oso_platform::process::pty::wait_readable(self.pipe.as_fd(), wakeup, None)?;
            Ok(ready.readable)
        }
        #[cfg(not(unix))]
        {
            let _ = wakeup;
            Ok(true)
        }
    }
}

/// What [`Pending::next`] found.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// A line of at most [`MAX_LINE`] bytes, without its `\n`.
    Line(Vec<u8>),
    /// A line past it, of this many bytes, which were skipped.
    Long(usize),
    /// No whole line is in hand: more must be read.
    More,
}

/// Bytes read and not yet handed on as lines.
#[derive(Debug, Default)]
pub(super) struct Pending {
    bytes: Vec<u8>,
    /// What one read reads into, [`CHUNK`] bytes once it first reads.
    chunk: Vec<u8>,
    /// Where the next line starts, and from where no `\n` was looked for yet.
    start: usize,
    searched: usize,
    /// The bytes of a line past [`MAX_LINE`] skipped so far.
    skipped: Option<usize>,
}

impl Pending {
    /// What was read past the last whole line before, as an adopted stream's reader starts.
    pub(super) fn new(rest: Vec<u8>) -> Self {
        Self {
            bytes: rest,
            ..Self::default()
        }
    }

    /// The next whole line in hand.
    pub(super) fn next(&mut self) -> Next {
        let from = self.searched.max(self.start);
        let Some(at) = self.bytes[from..].iter().position(|byte| *byte == b'\n') else {
            let length = self.bytes.len() - self.start;
            if let Some(skipped) = &mut self.skipped {
                *skipped = skipped.saturating_add(length);
                self.discard();
            } else if length > MAX_LINE {
                self.skipped = Some(length);
                self.discard();
            } else {
                self.searched = self.bytes.len();
            }
            return Next::More;
        };
        let (start, end) = (self.start, from + at);
        self.start = end + 1;
        self.searched = self.start;
        match self.skipped.take() {
            Some(skipped) => Next::Long(skipped.saturating_add(end - start)),
            None if end - start > MAX_LINE => Next::Long(end - start),
            None => Next::Line(self.bytes[start..end].to_vec()),
        }
    }

    /// Reads once from `from`, after what is in hand: how many bytes, 0 at its end.
    pub(super) fn fill(&mut self, from: &mut impl Read) -> io::Result<usize> {
        self.bytes.drain(..self.start);
        self.searched -= self.start;
        self.start = 0;
        self.chunk.resize(CHUNK, 0);
        let read = from.read(&mut self.chunk)?;
        self.bytes.extend_from_slice(&self.chunk[..read]);
        Ok(read)
    }

    /// The last line, with no `\n`, once the pipe has ended.
    pub(super) fn last(&mut self) -> Option<Next> {
        let length = self.bytes.len() - self.start;
        let last = match self.skipped.take() {
            Some(skipped) => Some(Next::Long(skipped.saturating_add(length))),
            None if length == 0 => None,
            None if length > MAX_LINE => Some(Next::Long(length)),
            None => Some(Next::Line(self.bytes[self.start..].to_vec())),
        };
        self.discard();
        last
    }

    /// Whether the reader is between lines: no line it skips is part read.
    pub(super) fn between_lines(&self) -> bool {
        self.skipped.is_none()
    }

    /// What was read past the last whole line.
    pub(super) fn rest(&self) -> Vec<u8> {
        self.bytes[self.start..].to_vec()
    }

    fn discard(&mut self) {
        self.bytes.clear();
        self.start = 0;
        self.searched = 0;
    }
}

/// What the reader hands on of `next`, read by `driver` from process `pid`, noting in `kept` what it keeps.
fn of(driver: Driver, next: Next, pid: u32, kept: &mut Kept) -> Option<Item> {
    match next {
        Next::Line(line) => {
            let event = driver.parse(&line);
            kept.note(driver, &line, &event, None);
            Some(item(event, pid))
        }
        Next::Long(bytes) => Some(Item::Event(Event::Unreadable { bytes })),
        Next::More => None,
    }
}

/// Reads lines from `stdout`, after `rest`, until it ends, stopping between lines for a pause;
/// then, once the process ended, says how it ended (see [`Process::ended`]).
pub(super) fn read(
    driver: Driver,
    stdout: &mut Waiting,
    rest: Vec<u8>,
    queue: &SyncSender<Item>,
    (process, reaped): (&Process, &AtomicBool),
    err: &Mutex<Vec<u8>>,
    pausing: &Pausing,
) {
    let pid = process.id();
    let mut pending = Pending::new(rest);
    let mut kept = Kept::default();
    loop {
        if pending.between_lines()
            && let Some(pause) = pausing.readers_asked()
        {
            let (rest, lines) = (pending.rest(), Box::new(kept.clone()));
            pausing.reader_at(pause, stdout.pipe.try_clone().ok(), || {
                let _ = queue.send(Item::Paused(rest, lines));
            });
            continue;
        }
        let next = pending.next();
        if next == Next::More {
            match stdout.ready().and_then(|ready| match ready {
                true => pending.fill(&mut stdout.pipe).map(Some),
                false => Ok(None),
            }) {
                Ok(Some(0)) => {
                    if let Some(item) =
                        (pending.last()).and_then(|last| of(driver, last, pid, &mut kept))
                    {
                        let _ = queue.send(item);
                    }
                    break;
                }
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if of(driver, next, pid, &mut kept).is_some_and(|item| queue.send(item).is_err()) {
            break;
        }
    }
    let status = process.ended(reaped);
    pausing.end();
    let stderr =
        String::from_utf8_lossy(&err.lock().unwrap_or_else(PoisonError::into_inner)).into_owned();
    let _ = queue.send(Item::Ended { status, stderr });
}

/// Keeps the last [`MAX_ERR`] bytes of `stderr` in `kept`, stopping for a pause; once it ends,
/// it waits for a pause or the stream's end, as its pipe still goes with a pause.
pub(super) fn keep_end(stderr: &mut Waiting, kept: &Mutex<Vec<u8>>, pausing: &Pausing) {
    let mut chunk = [0_u8; 4096];
    let mut open = true;
    loop {
        if let Some(pause) = pausing.readers_asked() {
            pausing.err_at(pause, stderr.pipe.try_clone().ok());
            continue;
        }
        if !open {
            if pausing.idle() {
                return;
            }
            continue;
        }
        let read = stderr.ready().and_then(|ready| match ready {
            true => stderr.pipe.read(&mut chunk).map(Some),
            false => Ok(None),
        });
        match read {
            Ok(None) => {}
            Ok(Some(0)) => open = false,
            Ok(Some(read)) => {
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                kept.extend_from_slice(&chunk[..read]);
                let over = kept.len().saturating_sub(MAX_ERR);
                kept.drain(..over);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => open = false,
        }
    }
}
