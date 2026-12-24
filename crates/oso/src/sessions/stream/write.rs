//! `oso-native-write`: the person's messages, oso's requests and the answers to the CLI's
//! requests, written on a native session's standard input in order (ADR 0165, step 2; ADR
//! 0195), and its stop for a pause (ADR 0281).
//!
//! Must not depend on: the UI thread; [`offer`] never waits.

use std::fs::File;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use super::pause::Pausing;
use super::{MAX_ANSWERS, MAX_REPLIES, MAX_WAITING, NotSent};
use crate::sessions::driver::event::ask::Reply;
use crate::sessions::driver::talk::Talk;

/// The replies' place in a queue, and the most each place holds.
const REPLIES: usize = 2;
const MOST: [usize; 3] = [MAX_WAITING, MAX_ANSWERS, MAX_REPLIES];

/// A line for the writer.
#[derive(Debug)]
pub(super) enum Line {
    /// A message or one of oso's requests, ending in `\n`.
    Text(String),
    /// The answer to the CLI's request `request_id`.
    Answer { request_id: String, reply: Reply },
    /// What the driver itself answers to a line it read, ending in `\n`.
    Reply(String),
    /// Pause number `n`: what waited before it is written; the writer stops here.
    Pause(u64),
}

impl Line {
    /// Its place in the queue: the lines', the answers', the replies', or none, for a pause.
    fn place(&self) -> Option<usize> {
        match self {
            Self::Text(_) => Some(0),
            Self::Answer { .. } => Some(1),
            Self::Reply(_) => Some(REPLIES),
            Self::Pause(_) => None,
        }
    }
}

/// The writer's queue: [`MAX_WAITING`] lines, the answers' place of [`MAX_ANSWERS`], the
/// replies' of [`MAX_REPLIES`], and one pause.
#[derive(Debug)]
pub(super) struct Queue {
    sender: SyncSender<Line>,
    /// How many lines, answers and replies wait. A reply waits until it is written, so that a
    /// process that does not read gets no more of them.
    held: Arc<[AtomicUsize; 3]>,
}

/// What the writer takes from its queue.
pub(super) struct Lines {
    lines: Receiver<Line>,
    held: Arc<[AtomicUsize; 3]>,
}

impl Queue {
    pub(super) fn new() -> (Self, Lines) {
        let (sender, lines) = mpsc::sync_channel(MOST.iter().sum::<usize>() + 1);
        let held: Arc<[AtomicUsize; 3]> = Arc::default();
        let lines = Lines {
            lines,
            held: Arc::clone(&held),
        };
        (Self { sender, held }, lines)
    }

    /// Holds a line's place, so that a line is only made, and remembered as sent, when it has one:
    /// refused as [`offer`] refuses.
    fn hold(&self) -> Result<Held, NotSent> {
        take(&self.held, 0)?;
        Ok(Held(Some(Arc::clone(&self.held))))
    }

    /// Puts pause `n` after what waits, never waiting: refused if the queue is full, as when an
    /// earlier pause that was resumed still waits in it, or closed.
    pub(super) fn pause(&self, n: u64) -> Result<(), NotSent> {
        self.sender.try_send(Line::Pause(n)).map_err(|e| match e {
            mpsc::TrySendError::Full(_) => NotSent::Full,
            mpsc::TrySendError::Disconnected(_) => NotSent::Closed,
        })
    }
}

/// A line's place, given back unless the line goes.
struct Held(Option<Arc<[AtomicUsize; 3]>>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(held) = &self.0 {
            held[0].fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// Takes one of `place`, if it is not full.
fn take(held: &[AtomicUsize; 3], place: usize) -> Result<(), NotSent> {
    held[place]
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            (n < MOST[place]).then_some(n + 1)
        })
        .map(drop)
        .map_err(|_| NotSent::Full)
}

/// A session's input: its writer's queue, until it closes. The stream alone keeps it open; the
/// reading thread, which has replies to give, has only a [`Replies`].
#[derive(Debug)]
pub(super) struct Input(Arc<Mutex<Option<Queue>>>);

/// The way into an [`Input`] for replies, which does not keep it open.
pub(super) struct Replies(Weak<Mutex<Option<Queue>>>);

impl Input {
    pub(super) fn new(queue: Queue) -> Self {
        Self(Arc::new(Mutex::new(Some(queue))))
    }

    pub(super) fn replies(&self) -> Replies {
        Replies(Arc::downgrade(&self.0))
    }

    /// What `with` gives of the queue, unless the input closed.
    pub(super) fn with<T>(
        &self,
        with: impl FnOnce(&Queue) -> Result<T, NotSent>,
    ) -> Result<T, NotSent> {
        let queue = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        with(queue.as_ref().ok_or(NotSent::Closed)?)
    }

    /// Puts the line that `make` makes on the queue, never waiting for the writer. It is made
    /// only once it has a place, and with no lock of the queue's held: a driver remembers a line
    /// it made as sent.
    pub(super) fn made(&self, make: impl FnOnce() -> Option<String>) -> Result<(), NotSent> {
        let mut place = self.with(Queue::hold)?;
        let line = make().ok_or(NotSent::Unable)?;
        self.with(|queue| {
            queue
                .sender
                .try_send(Line::Text(line))
                .map_err(|_| NotSent::Closed)?;
            // The writer gives it back.
            place.0 = None;
            Ok(())
        })
    }

    /// Closes it: the writer ends once it has written what waits.
    pub(super) fn close(&self) {
        close(&self.0);
    }
}

fn close(queue: &Mutex<Option<Queue>>) {
    drop(queue.lock().unwrap_or_else(PoisonError::into_inner).take());
}

impl Replies {
    /// Puts `reply` on the queue in the replies' place, never waiting.
    pub(super) fn offer(&self, reply: String) -> Result<(), NotSent> {
        let queue = self.0.upgrade().ok_or(NotSent::Closed)?;
        let queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
        offer(queue.as_ref().ok_or(NotSent::Closed)?, Line::Reply(reply))
    }

    /// Closes the input, as [`Input::close`] does.
    pub(super) fn close(&self) {
        if let Some(queue) = self.0.upgrade() {
            close(&queue);
        }
    }
}

/// Puts `line` on the writer's queue `input`, in its place, never waiting.
pub(super) fn offer(input: &Queue, line: Line) -> Result<(), NotSent> {
    let Some(place) = line.place() else {
        return Err(NotSent::Full);
    };
    let held = &input.held[place];
    take(&input.held, place)?;
    // The channel holds every place, so only a closed one refuses.
    input.sender.try_send(line).map_err(|e| {
        held.fetch_sub(1, Ordering::AcqRel);
        match e {
            mpsc::TrySendError::Full(_) => NotSent::Full,
            mpsc::TrySendError::Disconnected(_) => NotSent::Closed,
        }
    })
}

/// Writes each line of `lines` on `stdin` until the queue goes, as the input closes, or a
/// write fails, as when the process has ended; then `stdin` closes. An answer's line is made
/// here, by `talk`, and is none for a request no longer open. At a pause it stops, giving
/// `pausing` a copy of `stdin` made by `copy`.
pub(super) fn write<W: Write>(
    talk: impl Into<Talk>,
    mut stdin: W,
    lines: &Lines,
    pausing: &Pausing,
    copy: impl Fn(&W) -> Option<File>,
) {
    let talk = talk.into();
    while let Ok(line) = lines.lines.recv() {
        let place = line.place();
        if let Some(place @ ..REPLIES) = place {
            lines.held[place].fetch_sub(1, Ordering::AcqRel);
        }
        let text = match line {
            Line::Text(text) | Line::Reply(text) => text,
            Line::Answer { request_id, reply } => match talk.answer(&request_id, reply) {
                Some(text) => text,
                None => continue,
            },
            Line::Pause(n) => {
                pausing.writer_at(n, copy(&stdin));
                continue;
            }
        };
        if stdin
            .write_all(text.as_bytes())
            .and_then(|()| stdin.flush())
            .is_err()
        {
            return;
        }
        if place == Some(REPLIES) {
            lines.held[REPLIES].fetch_sub(1, Ordering::AcqRel);
        }
    }
}
