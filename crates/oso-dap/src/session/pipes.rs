//! A running adapter's threads (ADR 0371): the writer, which owns its input; the reader, which hands
//! each message to the session's thread unparsed; and one that keeps the last of its error stream.
//! Where the messages go over a connection, one more takes the output.
//!
//! Must not depend on: what messages mean; these threads move bytes.
//!
//! - The writer's queue holds [`WRITES_MAX`] messages. An adapter that does not read fills it, and the
//!   session ends rather than waits.
//! - The reader hands over [`READS_MAX`] messages and then waits until one was looked at, so an
//!   adapter that writes faster than oso reads is held up by its own pipe.
//! - What an adapter with a connection writes to its own streams is reported as printed at once. It is
//!   never held up, as the outbox drops the oldest.
//! - The end of a session waits for the last of the error stream, which says why an adapter ended, but
//!   at most [`ERRORS_WAIT`]: a process that was left may hold the stream open.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use oso_lsp::framing::{self, Reader};
use oso_platform::control::ControlStream;

use crate::limits::{
    ERROR_LINES_MAX, ERRORS_BYTES_MAX, READS_MAX, WORDS_BYTES_MAX, WRITES_MAX, shown,
};

use super::outbox::Outbox;
use super::{Event, OutputKind};

/// How long the end waits for the error stream to end, once the adapter has. What it wrote is in the
/// pipe by then, so this is only for the thread to come to it on a busy machine.
const ERRORS_WAIT: Duration = Duration::from_secs(2);

/// The session thread's end of the pipes. Dropping it closes the adapter's input once what was queued
/// is written, and lets the reader end.
pub(super) struct Pipes {
    writes: SyncSender<Vec<u8>>,
    /// One for each message handed over and not looked at.
    reads: Receiver<()>,
    /// The connection, if the messages go over one.
    line: Option<ControlStream>,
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

    /// Closes the adapter's input once what was queued is written. The connection, if there is one, is to
    /// be shut once the adapter has ended.
    pub(super) fn close(self) -> Option<ControlStream> {
        self.line
    }
}

/// The input of an adapter with a connection: once the writer is done with it, the adapter reads its end.
struct Outgoing(ControlStream);

impl Write for Outgoing {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        self.0.shutdown_write();
    }
}

/// The last of the error stream.
#[derive(Clone, Default)]
pub(super) struct Errors(Arc<Stream>);

#[derive(Default)]
struct Stream {
    kept: Mutex<Kept>,
    ended: Condvar,
}

#[derive(Default)]
struct Kept {
    bytes: VecDeque<u8>,
    /// Nothing more comes.
    ended: bool,
}

impl Errors {
    fn add(&self, bytes: &[u8]) {
        let mut kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.bytes.extend(bytes);
        let over = kept.bytes.len().saturating_sub(ERRORS_BYTES_MAX);
        kept.bytes.drain(..over);
    }

    fn end(&self) {
        let mut kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.ended = true;
        self.0.ended.notify_all();
    }

    /// Waits until it ended, but at most [`ERRORS_WAIT`].
    fn wait(&self) {
        let kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
        drop((self.0.ended).wait_timeout_while(kept, ERRORS_WAIT, |kept| !kept.ended));
    }

    /// Its [`Self::lines`] once it ended, or those there are after [`ERRORS_WAIT`].
    fn last_lines(&self) -> Vec<String> {
        self.wait();
        self.lines()
    }

    /// Its last lines, ready for rows. Empty ones are left out.
    fn lines(&self) -> Vec<String> {
        let mut kept = self.0.kept.lock().unwrap_or_else(PoisonError::into_inner);
        let text = String::from_utf8_lossy(kept.bytes.make_contiguous());
        let mut lines: Vec<String> = (text.lines().rev())
            .filter(|line| !line.trim().is_empty())
            .take(ERROR_LINES_MAX)
            .map(|line| shown(line, WORDS_BYTES_MAX))
            .collect();
        lines.reverse();
        lines
    }
}

/// The adapter's own streams that carry no messages.
pub(super) struct Aside {
    errors: Errors,
    /// Its output, if that carries none. Only its end is kept.
    output: Option<Errors>,
}

impl Aside {
    /// The last lines of the error stream, once all was read, or those there are after [`ERRORS_WAIT`].
    pub(super) fn last_lines(&self) -> Vec<String> {
        if let Some(output) = &self.output {
            output.wait();
        }
        self.errors.last_lines()
    }
}

/// The name of a thread of session `number`.
fn named(number: usize, letter: &str) -> thread::Builder {
    thread::Builder::new().name(format!("oso-debug-{number}{letter}"))
}

/// Keeps the last of an error stream beside the messages.
pub(super) fn keep_errors(number: usize, stderr: ChildStderr) -> io::Result<Aside> {
    let errors = Errors::default();
    let kept = errors.clone();
    named(number, "e").spawn(move || {
        read_all(stderr, |bytes| kept.add(bytes));
        kept.end();
    })?;
    Ok(Aside {
        errors,
        output: None,
    })
}

/// Reports both streams of an adapter with a connection as printed, and keeps the last of the errors.
pub(super) fn report_prints(
    number: usize,
    (stdout, stderr): (ChildStdout, ChildStderr),
    outbox: &Arc<Outbox>,
) -> io::Result<Aside> {
    let (errors, output) = (Errors::default(), Errors::default());
    let (kept, said) = (errors.clone(), Arc::clone(outbox));
    named(number, "e").spawn(move || {
        let mut text = Text::default();
        read_all(stderr, |bytes| {
            kept.add(bytes);
            said.printed(OutputKind::ProgramErrors, text.take(bytes));
        });
        said.printed(OutputKind::ProgramErrors, text.rest());
        kept.end();
    })?;
    let (kept, said) = (output.clone(), Arc::clone(outbox));
    named(number, "o").spawn(move || {
        let mut text = Text::default();
        read_all(stdout, |bytes| {
            said.printed(OutputKind::Program, text.take(bytes));
        });
        said.printed(OutputKind::Program, text.rest());
        kept.end();
    })?;
    Ok(Aside {
        errors,
        output: Some(output),
    })
}

/// Bytes that come in pieces, as text: a character cut by the end of a piece goes with the next.
#[derive(Default)]
struct Text(Vec<u8>);

impl Text {
    fn take(&mut self, bytes: &[u8]) -> String {
        self.0.extend_from_slice(bytes);
        let cut = match self.0.utf8_chunks().last() {
            // No more than the start of one character.
            Some(last) if starts_one(last.invalid()) => self.0.len() - last.invalid().len(),
            _ => self.0.len(),
        };
        let rest = self.0.split_off(cut);
        String::from_utf8_lossy(&std::mem::replace(&mut self.0, rest)).into_owned()
    }

    fn rest(&mut self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut self.0)).into_owned()
    }
}

/// Whether `bytes` can be the start of a character whose rest is still to come.
fn starts_one(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_err_and(|error| error.error_len().is_none())
}

/// Starts the threads for the messages of session `number`, over the adapter's streams.
pub(super) fn over_streams(
    number: usize,
    (stdin, stdout): (ChildStdin, ChildStdout),
    events: &Sender<Event>,
) -> io::Result<Pipes> {
    start(number, stdin, stdout, None, events)
}

/// Starts them over the connection `line`.
pub(super) fn over_line(
    number: usize,
    line: ControlStream,
    events: &Sender<Event>,
) -> io::Result<Pipes> {
    let (input, output) = (Outgoing(line.try_clone()?), line.try_clone()?);
    start(number, input, output, Some(line), events)
}

/// Both threads say on `events` how they ended.
fn start(
    number: usize,
    input: impl Write + Send + 'static,
    output: impl Read + Send + 'static,
    line: Option<ControlStream>,
    events: &Sender<Event>,
) -> io::Result<Pipes> {
    let (writes, frames) = mpsc::sync_channel(WRITES_MAX);
    let (handed, reads) = mpsc::sync_channel(READS_MAX);
    let said = events.clone();
    named(number, "w").spawn(move || write(input, &frames, &said))?;
    let said = events.clone();
    named(number, "r").spawn(move || read(output, &handed, &said))?;
    Ok(Pipes {
        writes,
        reads,
        line,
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

/// Gives each piece of `stream` to `piece` until it ends or breaks.
fn read_all(mut stream: impl Read, mut piece: impl FnMut(&[u8])) {
    let mut bytes = vec![0; 8 << 10];
    loop {
        match stream.read(&mut bytes) {
            Ok(0) => return,
            Ok(read) => piece(&bytes[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

#[cfg(test)]
mod tests;
