//! A running adapter's three pipe threads (ADR 0371): the writer, which owns its input; the reader,
//! which hands each message to the session's thread unparsed; and one that keeps the last of its error
//! stream.
//!
//! Must not depend on: what messages mean; these threads move bytes.
//!
//! - The writer's queue holds [`WRITES_MAX`] messages. An adapter that does not read fills it, and the
//!   session ends rather than waits.
//! - The reader hands over [`READS_MAX`] messages and then waits until one was looked at, so an
//!   adapter that writes faster than oso reads is held up by its own pipe.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use oso_lsp::framing::{self, Reader};

use crate::limits::{
    ERROR_LINES_MAX, ERRORS_BYTES_MAX, READS_MAX, WORDS_BYTES_MAX, WRITES_MAX, shown,
};

use super::Event;

/// The session thread's end of the pipes. Dropping it closes the adapter's input once what was queued
/// is written, and lets the reader end.
pub(super) struct Pipes {
    writes: SyncSender<Vec<u8>>,
    /// One for each message handed over and not looked at.
    reads: Receiver<()>,
    pub(super) errors: Errors,
}

/// The queue is full: the adapter does not read.
pub(super) struct Full;

impl Pipes {
    /// Queues `body`, framed. Never waits.
    pub(super) fn send(&self, body: &[u8]) -> Result<(), Full> {
        match self.writes.try_send(framing::encode(body)) {
            Err(mpsc::TrySendError::Full(_)) => Err(Full),
            // A writer that ended has said why on the events.
            _ => Ok(()),
        }
    }

    /// A message was looked at: the reader may hand over one more.
    pub(super) fn looked(&self) {
        let _ = self.reads.try_recv();
    }
}

/// The last of the error stream.
#[derive(Clone, Default)]
pub(super) struct Errors(Arc<Mutex<VecDeque<u8>>>);

impl Errors {
    fn add(&self, bytes: &[u8]) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.extend(bytes);
        let over = kept.len().saturating_sub(ERRORS_BYTES_MAX);
        kept.drain(..over);
    }

    /// Its last lines, ready for rows. Empty ones are left out.
    pub(super) fn lines(&self) -> Vec<String> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let text = String::from_utf8_lossy(kept.make_contiguous());
        let mut lines: Vec<String> = (text.lines().rev())
            .filter(|line| !line.trim().is_empty())
            .take(ERROR_LINES_MAX)
            .map(|line| shown(line, WORDS_BYTES_MAX))
            .collect();
        lines.reverse();
        lines
    }
}

/// Starts the three threads of session `number`. The first two say on `events` how they ended.
pub(super) fn start(
    number: usize,
    (stdin, stdout, stderr): (ChildStdin, ChildStdout, ChildStderr),
    events: &Sender<Event>,
) -> io::Result<Pipes> {
    let named = |letter: &str| thread::Builder::new().name(format!("oso-debug-{number}{letter}"));
    let (writes, frames) = mpsc::sync_channel(WRITES_MAX);
    let (handed, reads) = mpsc::sync_channel(READS_MAX);
    let errors = Errors::default();
    let said = events.clone();
    named("w").spawn(move || write(stdin, &frames, &said))?;
    let said = events.clone();
    named("r").spawn(move || read(stdout, &handed, &said))?;
    let kept = errors.clone();
    named("e").spawn(move || read_errors(stderr, &kept))?;
    Ok(Pipes {
        writes,
        reads,
        errors,
    })
}

/// Writes each message queued until the queue closes, then closes the input.
fn write(mut stdin: impl Write, frames: &Receiver<Vec<u8>>, events: &Sender<Event>) {
    for frame in frames {
        if let Err(error) = stdin.write_all(&frame).and_then(|()| stdin.flush()) {
            let _ = events.send(Event::WriteFailed(error.kind()));
            return;
        }
    }
}

/// Hands each message over until the output ends or breaks, or the session does.
fn read(stdout: impl Read, handed: &SyncSender<()>, events: &Sender<Event>) {
    let mut reader = Reader::new(stdout);
    loop {
        let end = match reader.next_frame() {
            Ok(Some(frame)) => {
                if handed.send(()).is_err() || events.send(Event::Frame(frame)).is_err() {
                    return;
                }
                continue;
            }
            Ok(None) => None,
            Err(error) => Some(error),
        };
        let _ = events.send(Event::ReadEnd(end));
        return;
    }
}

fn read_errors(mut stderr: impl Read, kept: &Errors) {
    let mut piece = vec![0; 8 << 10];
    loop {
        match stderr.read(&mut piece) {
            Ok(0) => return,
            Ok(read) => kept.add(&piece[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests;
