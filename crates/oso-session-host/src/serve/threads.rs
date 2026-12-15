//! The host's threads, each blocked on one thing and telling the deciding thread what came:
//! `claude`'s output, by lines, which waits while the log is full; its standard error, in
//! pieces; its input, written a whole line at a time; the socket's connections, judged before
//! the decider sees them; the owner's frames; and `SIGTERM`. A look is answered on the thread
//! that judged it, with what the decider says, so a looker that does not read holds up no one.
//!
//! Must not depend on: the log; the decider keeps it, and these only carry.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::process::{ChildStderr, ChildStdin, ChildStdout};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use oso_platform::control::{ControlListener, ControlStream};
use oso_platform::process::Termination;

use crate::limits::{LOOK_AGAIN, MAX_LINE, PENDING, QUIET_PEER, STDERR_PIECE};
use crate::proof::{Expected, judge, judge_look};
use crate::wire::{FromHost, Looked, Refusal, Rereading, ToHost, read_frame, write_frame};

/// What a thread tells the decider.
pub(super) enum Event {
    /// A line of `claude`'s output, without its newline.
    Out(Vec<u8>),
    /// A line of output over the limit, of so many bytes, not kept.
    Skipped(u64),
    /// `claude`'s output ended.
    OutEnded,
    /// A piece of its standard error.
    Err(Vec<u8>),
    ErrEnded,
    /// A line was written whole to its input.
    Written(Vec<u8>),
    /// Its input could not be written: it closed it, or ended.
    InputFailed,
    /// A peer proved itself and asks to attach. It speaks a version this host does: there is
    /// one so far, so which is not kept.
    Candidate {
        stream: ControlStream,
    },
    /// A peer proved itself and looks: what the host is goes to `reply`.
    Look {
        reply: SyncSender<Looked>,
    },
    /// A frame from the connection `id`.
    Frame {
        id: u64,
        frame: ToHost,
    },
    /// The connection `id` ended, or sent what is not a frame.
    Gone {
        id: u64,
    },
    /// `SIGTERM` came.
    Terminate,
}

/// Whether `claude`'s output may be read: not while the log is full, nor while a line's worth
/// waits for the decider.
pub(super) struct Gate {
    paused: Mutex<bool>,
    changed: Condvar,
    /// The bytes of lines sent and not yet logged.
    in_flight: AtomicUsize,
}

impl Gate {
    pub(super) fn new() -> Arc<Self> {
        Arc::new(Self {
            paused: Mutex::new(false),
            changed: Condvar::new(),
            in_flight: AtomicUsize::new(0),
        })
    }

    /// Pauses or resumes reading.
    pub(super) fn set(&self, paused: bool) {
        let mut now = self
            .paused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *now != paused {
            *now = paused;
            self.changed.notify_all();
        }
    }

    /// The decider logged `bytes` of what was sent.
    pub(super) fn logged(&self, bytes: usize) {
        self.in_flight.fetch_sub(bytes, Ordering::AcqRel);
        self.changed.notify_all();
    }

    fn wait_open(&self) {
        let mut paused = self
            .paused
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        while *paused || self.in_flight.load(Ordering::Acquire) >= MAX_LINE {
            paused = self
                .changed
                .wait(paused)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }
}

fn start(name: &str, body: impl FnOnce() + Send + 'static) {
    // A thread that cannot start leaves its descriptor unread: the host then ends as its
    // parts end. There is nothing to report it to.
    let _ = std::thread::Builder::new()
        .name(name.to_owned())
        .stack_size(256 << 10)
        .spawn(body);
}

/// Reads `claude`'s output by lines.
pub(super) fn read_output(stdout: ChildStdout, gate: Arc<Gate>, events: SyncSender<Event>) {
    start("oso-host-out", move || {
        let mut reader = BufReader::with_capacity(64 << 10, stdout);
        loop {
            gate.wait_open();
            let Some((line, skipped)) = next_line(&mut reader) else {
                let _ = events.send(Event::OutEnded);
                return;
            };
            let event = match skipped {
                Some(bytes) => Event::Skipped(bytes),
                None => {
                    gate.in_flight.fetch_add(line.len(), Ordering::AcqRel);
                    Event::Out(line)
                }
            };
            if events.send(event).is_err() {
                return;
            }
        }
    });
}

/// The next line and, if it was over the limit, its length instead; `None` at the end with
/// nothing read. A last line with no newline is a line.
fn next_line(reader: &mut BufReader<ChildStdout>) -> Option<(Vec<u8>, Option<u64>)> {
    let mut line = Vec::new();
    let mut skipped: Option<u64> = None;
    loop {
        let buf = match reader.fill_buf() {
            Ok(buf) => buf,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => &[],
        };
        if buf.is_empty() {
            return (!line.is_empty() || skipped.is_some()).then_some((line, skipped));
        }
        let (part, ends, used) = match buf.iter().position(|&b| b == b'\n') {
            Some(at) => (&buf[..at], true, at + 1),
            None => (buf, false, buf.len()),
        };
        match &mut skipped {
            Some(bytes) => *bytes += part.len() as u64,
            None if line.len() + part.len() > MAX_LINE => {
                skipped = Some((line.len() + part.len()) as u64);
                line = Vec::new();
            }
            None => line.extend_from_slice(part),
        }
        reader.consume(used);
        if ends {
            return Some((line, skipped));
        }
    }
}

/// Reads `claude`'s standard error in pieces.
pub(super) fn read_stderr(mut stderr: ChildStderr, events: SyncSender<Event>) {
    start("oso-host-err", move || {
        let mut piece = vec![0; STDERR_PIECE];
        loop {
            let read = match stderr.read(&mut piece) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            };
            if events.send(Event::Err(piece[..read].to_vec())).is_err() {
                return;
            }
        }
        let _ = events.send(Event::ErrEnded);
    });
}

/// Writes each line to `claude`'s input whole, with its newline, until the sender goes: then
/// the input closes.
pub(super) fn write_input(
    mut stdin: ChildStdin,
    lines: Receiver<Vec<u8>>,
    events: SyncSender<Event>,
) {
    start("oso-host-in", move || {
        for line in lines {
            let mut whole = Vec::with_capacity(line.len() + 1);
            whole.extend_from_slice(&line);
            whole.push(b'\n');
            if stdin
                .write_all(&whole)
                .and_then(|()| stdin.flush())
                .is_err()
            {
                let _ = events.send(Event::InputFailed);
                return;
            }
            if events.send(Event::Written(line)).is_err() {
                return;
            }
        }
    });
}

/// Takes connections and judges each on a thread of its own, at most [`PENDING`] at once; a
/// peer that proves itself goes to the decider, which alone knows whether there is an owner.
pub(super) fn accept(listener: ControlListener, expected: Expected, events: SyncSender<Event>) {
    start("oso-host-accept", move || {
        let judging = Arc::new(AtomicUsize::new(0));
        let expected = Arc::new(expected);
        loop {
            let Ok(stream) = listener.accept() else {
                // A failed accept (no descriptor left) is retried, not spun on.
                std::thread::sleep(Duration::from_millis(100));
                continue;
            };
            if judging.fetch_add(1, Ordering::AcqRel) >= PENDING {
                judging.fetch_sub(1, Ordering::AcqRel);
                continue;
            }
            let (judging, expected, events) = (judging.clone(), expected.clone(), events.clone());
            start("oso-host-judge", move || {
                hear(stream, &expected, &events);
                judging.fetch_sub(1, Ordering::AcqRel);
            });
        }
    });
}

/// A peer's first frame, judged: a hello's peer goes to the decider as a candidate, a look is
/// answered here, and any other is refused.
fn hear(mut stream: ControlStream, expected: &Expected, events: &SyncSender<Event>) {
    if (stream.set_read_timeout(Some(QUIET_PEER)))
        .and_then(|()| stream.set_write_timeout(Some(QUIET_PEER)))
        .is_err()
    {
        return;
    }
    let first = read_frame(&mut stream)
        .ok()
        .flatten()
        .and_then(|body| ToHost::from_body(&body).ok());
    let verdict = match first {
        Some(ToHost::Hello(attach)) => judge(&stream, &attach, expected).map(|_| false),
        Some(ToHost::Look { versions }) => judge_look(&stream, versions, expected).map(|_| true),
        _ => Err(Refusal::Malformed),
    };
    match verdict {
        Ok(false) => {
            if stream.set_read_timeout(None).is_ok() {
                let _ = events.send(Event::Candidate { stream });
            }
        }
        Ok(true) => answer_look(stream, events),
        Err(why) => {
            let _ = write_frame(&mut stream, &FromHost::Refused(why).to_bytes());
        }
    }
}

/// Asks the decider what the host is, and tells the peer of `stream`, which then closes. The
/// decider answers at once; a peer that does not read is dropped after [`QUIET_PEER`].
fn answer_look(mut stream: ControlStream, events: &SyncSender<Event>) {
    let (reply, looked) = mpsc::sync_channel(1);
    if events.send(Event::Look { reply }).is_err() {
        return;
    }
    if let Ok(looked) = looked.recv_timeout(QUIET_PEER) {
        let _ = write_frame(&mut stream, &FromHost::Looked(looked).to_bytes());
    }
}

/// Reads the owner's frames from `stream`, the connection `id`, until it ends.
pub(super) fn read_owner(id: u64, stream: ControlStream, events: SyncSender<Event>) {
    start("oso-host-owner", move || {
        // Read again every `LOOK_AGAIN`: macOS may not wake the read when the host shuts the
        // connection down (`orphan`) while the owner writes a frame. Without the timeout, the
        // read still ends once the owner's end closes.
        let _ = stream.set_read_timeout(Some(LOOK_AGAIN));
        let mut stream = Rereading(stream);
        loop {
            let frame = read_frame(&mut stream)
                .ok()
                .flatten()
                .and_then(|body| ToHost::from_body(&body).ok());
            let event = match frame {
                Some(frame) => Event::Frame { id, frame },
                None => Event::Gone { id },
            };
            let gone = matches!(event, Event::Gone { .. });
            if events.send(event).is_err() || gone {
                return;
            }
        }
    });
}

/// Tells the decider when `SIGTERM` comes.
pub(super) fn wait_termination(termination: Termination, events: SyncSender<Event>) {
    start("oso-host-signals", move || {
        if termination.wait().is_ok() {
            let _ = events.send(Event::Terminate);
        }
    });
}
