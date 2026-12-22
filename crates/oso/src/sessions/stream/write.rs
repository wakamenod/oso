//! `oso-native-write`: the person's messages, oso's requests and the answers to the CLI's
//! requests, written on a native session's standard input in order (ADR 0165, step 2; ADR
//! 0195), and its stop for a pause (ADR 0281).
//!
//! Must not depend on: the UI thread; [`offer`] never waits.

use std::fs::File;
use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};

use serde_json::Value;

use super::pause::Pausing;
use super::{MAX_ANSWERS, MAX_WAITING, NotSent};
use crate::sessions::driver::claude::wire::permission;

/// A line for the writer.
#[derive(Debug)]
pub(super) enum Line {
    /// A message or one of oso's requests, ending in `\n`.
    Text(String),
    /// The answer to the CLI's request `request_id`: its permission result.
    Answer { request_id: String, result: Value },
    /// The refusal of the CLI's request `request_id`, saying why.
    Refuse { request_id: String, why: String },
    /// Pause number `n`: what waited before it is written; the writer stops here.
    Pause(u64),
}

impl Line {
    /// Its place in the queue: the lines', the answers', or neither, for a pause.
    fn place(&self) -> Option<usize> {
        match self {
            Self::Text(_) => Some(0),
            Self::Answer { .. } | Self::Refuse { .. } => Some(1),
            Self::Pause(_) => None,
        }
    }
}

/// The writer's queue: [`MAX_WAITING`] lines, the answers' place of [`MAX_ANSWERS`], and one
/// pause.
#[derive(Debug)]
pub(super) struct Queue {
    sender: SyncSender<Line>,
    /// How many lines, and how many answers, wait.
    held: Arc<[AtomicUsize; 2]>,
}

/// What the writer takes from its queue.
pub(super) struct Lines {
    lines: Receiver<Line>,
    held: Arc<[AtomicUsize; 2]>,
}

impl Queue {
    pub(super) fn new() -> (Self, Lines) {
        let (sender, lines) = mpsc::sync_channel(MAX_WAITING + MAX_ANSWERS + 1);
        let held: Arc<[AtomicUsize; 2]> = Arc::default();
        let lines = Lines {
            lines,
            held: Arc::clone(&held),
        };
        (Self { sender, held }, lines)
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

/// Puts `line` on the writer's queue `input`, in its place, never waiting.
pub(super) fn offer(input: &Queue, line: Line) -> Result<(), NotSent> {
    let Some(place) = line.place() else {
        return Err(NotSent::Full);
    };
    let held = &input.held[place];
    let most = [MAX_WAITING, MAX_ANSWERS][place];
    held.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
        (n < most).then_some(n + 1)
    })
    .map_err(|_| NotSent::Full)?;
    // The channel holds both places, so only a closed one refuses.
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
/// here. At a pause it stops, giving `pausing` a copy of `stdin` made by `copy`.
pub(super) fn write<W: Write>(
    mut stdin: W,
    lines: &Lines,
    pausing: &Pausing,
    copy: impl Fn(&W) -> Option<File>,
) {
    while let Ok(line) = lines.lines.recv() {
        if let Some(place) = line.place() {
            lines.held[place].fetch_sub(1, Ordering::AcqRel);
        }
        let text = match line {
            Line::Text(text) => text,
            Line::Answer { request_id, result } => permission::answer(&request_id, &result),
            Line::Refuse { request_id, why } => permission::refuse(&request_id, &why),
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
    }
}
