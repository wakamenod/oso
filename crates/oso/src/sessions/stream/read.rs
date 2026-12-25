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
//! - A line's replies go to the writer's queue. When their place is full, or what the driver
//!   remembers broke, the reader ends the process as a stop does and notes why ([`Failed`]):
//!   an agent whose request got no answer would wait for ever, and say nothing.
//! - An adopted stream's reader reads the `rest` it was given before its pipe.

use std::fs::File;
use std::io::{self, Read};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::SyncSender;
use std::sync::{Mutex, PoisonError};

use oso_platform::process::Signal;
use oso_platform::process::pty::Wakeup;

use super::kept::Kept;
use super::pause::Pausing;
use super::process::Process;
use super::write::Replies;
use super::{Failed, MAX_ERR, NotSent, Noted, Requested, STOP_WAIT};
use crate::sessions::driver::event::ask::Request;
use crate::sessions::driver::event::{Event, MAX_LINE};
use crate::sessions::driver::opencode::reader::Own;
use crate::sessions::driver::talk::Talk;
use crate::sessions::native::past::Past;

/// How much is read from standard output at a time, at most.
const CHUNK: usize = 64 << 10;

/// What the reader gives the batcher.
pub(super) enum Item {
    Event(Event),
    /// A call's request, handed on at once after the events before it.
    Asked(Box<Requested>),
    /// The conversation's earlier turns, as opencode sent them again (ADR 0341, step 7.2).
    Past(Box<Past>),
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
        Event::Opencode(own) => match *own {
            Own::Loaded(loaded) => Item::Past(Box::new(Past::loaded(*loaded))),
            own => Item::Event(Event::Opencode(Box::new(own))),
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

/// The process a reader reads, and what it changes of its stream.
pub(super) struct Ours<'a> {
    pub(super) process: &'a Process,
    pub(super) reaped: &'a AtomicBool,
    pub(super) replies: Replies,
    pub(super) failed: &'a Noted,
}

impl Ours<'_> {
    /// Notes `why` the stream cannot go on, closes the input and ends the process as a stop does.
    fn end(&self, why: Failed, pausing: &Pausing) {
        self.failed.note(why);
        self.replies.close();
        pausing.end();
        self.process.signal_group(Signal::Terminate);
        if !self.process.ended_within(STOP_WAIT) {
            self.process.signal_group(Signal::Kill);
        }
    }
}

/// Why the reader stops.
enum Stopped {
    /// Nothing takes what it reads.
    Unheard,
    Failed(Failed),
}

/// Hands on to `queue` what `next`, read by `talk` from process `pid`, says, noting in `kept` what
/// it keeps, and puts its replies on the writer's queue.
fn hand_on(
    talk: &Talk,
    next: Next,
    (pid, kept): (u32, &mut Kept),
    queue: &SyncSender<Item>,
    replies: &Replies,
) -> Result<(), Stopped> {
    let line = match next {
        Next::Line(line) => line,
        Next::Long(bytes) => {
            let item = Item::Event(Event::Unreadable { bytes });
            return queue.send(item).map_err(|_| Stopped::Unheard);
        }
        Next::More => return Ok(()),
    };
    let mut heard = true;
    let reply = talk.read(&line, |event| {
        if let Some(driver) = talk.plain() {
            kept.note(driver, &line, &event, None);
        }
        heard = heard && queue.send(item(event, pid)).is_ok();
    });
    let reply = reply.map_err(|_| Stopped::Failed(Failed::Broken))?;
    for line in reply {
        // Once the input closed, the process is ending, and needs none.
        if replies.offer(line) == Err(NotSent::Full) {
            return Err(Stopped::Failed(Failed::NotReading));
        }
    }
    heard.then_some(()).ok_or(Stopped::Unheard)
}

/// Reads lines from `stdout`, after `rest`, until it ends, stopping between lines for a pause;
/// then, once the process ended, says how it ended (see [`Process::ended`]).
pub(super) fn read(
    talk: &Talk,
    stdout: &mut Waiting,
    rest: Vec<u8>,
    queue: &SyncSender<Item>,
    ours: &Ours<'_>,
    err: &Mutex<Vec<u8>>,
    pausing: &Pausing,
) {
    let pid = ours.process.id();
    let mut pending = Pending::new(rest);
    let mut kept = Kept::default();
    let stopped = loop {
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
                    let last = pending.last().unwrap_or(Next::More);
                    break hand_on(talk, last, (pid, &mut kept), queue, &ours.replies);
                }
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break Ok(()),
            }
        }
        let handed = hand_on(talk, next, (pid, &mut kept), queue, &ours.replies);
        if handed.is_err() {
            break handed;
        }
    };
    if let Err(Stopped::Failed(why)) = stopped {
        ours.end(why, pausing);
    }
    let status = ours.process.ended(ours.reaped);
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
