//! What Flutter's tool writes, read on threads of its own (ADR 0343, Safety): a stream in pieces, a
//! bounded number of them waiting; for a run, word that all the tool wrote was read, once it has
//! ended (`drain`); and for the daemon, the start of its errors, to say why it ended.
//!
//! Must not depend on: what a piece holds, or the editor.

use std::io::{self, Read};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};

use oso_platform::process::Child;

use crate::git::printable;
pub(super) use drain::{Drain, Ender, Pipe};

mod drain;

/// The most pieces of output read and not yet taken.
const PIECES: usize = 16;
/// The most bytes of a piece.
const PIECE: usize = 64 * 1024;
/// The most bytes kept of its errors: their start.
const MAX_ERRORS: usize = 4096;
/// The most characters said of why it ended.
const MAX_SAID: usize = 300;

/// A stream read on a thread of its own.
pub(super) struct Stream {
    /// One taken for each piece handled, which lets the reader send another.
    room: Receiver<()>,
}

impl Stream {
    /// Starts the thread `name`, which reads `from`: `send` takes each piece, and says whether to
    /// go on; `closed` is told of its end.
    pub(super) fn read(
        name: &str,
        from: impl Read + Send + 'static,
        send: impl Fn(Vec<u8>) -> bool + Send + 'static,
        closed: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let (pass, room) = mpsc::sync_channel(PIECES);
        thread::Builder::new().name(name.into()).spawn(move || {
            read_pieces(from, &pass, send, |_, _| {});
            closed();
        })?;
        Ok(Self { room })
    }

    /// As [`Stream::read`], for a tool whose end is told with the [`Ender`]: `drained` is called
    /// once, after every piece the tool wrote was sent, though what it left behind still holds
    /// the pipe.
    pub(super) fn read_past_end(
        name: &str,
        from: impl Pipe,
        send: impl Fn(Vec<u8>) -> bool + Send + 'static,
        drained: impl FnOnce() + Send + 'static,
        closed: impl FnOnce() + Send + 'static,
    ) -> io::Result<(Self, Ender)> {
        let (pass, room) = mpsc::sync_channel(PIECES);
        let (mut drain, ender) = Drain::new(drained)?;
        thread::Builder::new().name(name.into()).spawn(move || {
            read_pieces(from, &pass, send, |from, read| {
                drain.before_read(from, read)
            });
            drain.tell();
            closed();
        })?;
        Ok((Self { room }, ender))
    }

    /// A piece was handled: another may come.
    pub(super) fn handled(&self) {
        let _ = self.room.try_recv();
    }
}

/// What the reading threads share with the daemon's thread.
pub(super) struct Pipes {
    output: Stream,
    errors: Arc<Mutex<Vec<u8>>>,
    /// Ends once the errors were all read.
    reads_errors: JoinHandle<()>,
}

impl Pipes {
    /// Starts the threads that read what `child` writes: `send` takes each piece, and says
    /// whether to go on; `closed` is told of its output's end.
    pub(super) fn read(
        child: &mut Child,
        send: impl Fn(Vec<u8>) -> bool + Send + 'static,
        closed: impl FnOnce() + Send + 'static,
    ) -> io::Result<Self> {
        let (Some(stdout), Some(stderr)) = (child.stdout.take(), child.stderr.take()) else {
            return Err(io::Error::other("no output"));
        };
        let output = Stream::read("oso-flutter-read", stdout, send, closed)?;
        let errors = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&errors);
        let reads_errors = thread::Builder::new()
            .name("oso-flutter-err".into())
            .spawn(move || keep_start(stderr, &kept))?;
        Ok(Self {
            output,
            errors,
            reads_errors,
        })
    }

    /// A piece was handled: another may come.
    pub(super) fn handled(&self) {
        self.output.handled();
    }

    /// Whether the errors were read to their end.
    pub(super) fn errors_read(&self) -> bool {
        self.reads_errors.is_finished()
    }

    /// Why a daemon that ended `how` did, for a person: the first line of its errors, if any.
    pub(super) fn why_ended(&self, how: &str) -> String {
        let errors = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        let text = String::from_utf8_lossy(&errors);
        let line = text.lines().map(str::trim).find(|line| !line.is_empty());
        let said = line.map_or_else(|| how.to_owned(), |line| printable(line, MAX_SAID));
        format!("flutter daemon ended: {said}")
    }
}

/// Hands `send` what `from` gives, a piece at a time, each once there is room for it, until it
/// ends or nothing takes it. `before` each read is given `from` and how much the last one gave,
/// which was sent.
fn read_pieces<R: Read>(
    mut from: R,
    room: &SyncSender<()>,
    send: impl Fn(Vec<u8>) -> bool,
    mut before: impl FnMut(&R, usize),
) {
    let mut piece = vec![0; PIECE];
    let mut last = 0;
    loop {
        before(&from, std::mem::take(&mut last));
        let read = match from.read(&mut piece) {
            Ok(0) => return,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        if room.send(()).is_err() || !send(piece[..read].to_vec()) {
            return;
        }
        last = read;
    }
}

/// Reads `from` to its end and keeps the start of it, at most [`MAX_ERRORS`] bytes.
fn keep_start(mut from: impl Read, kept: &Mutex<Vec<u8>>) {
    let mut piece = [0; 4096];
    loop {
        match from.read(&mut piece) {
            Ok(0) => return,
            Ok(read) => {
                let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
                let room = MAX_ERRORS.saturating_sub(kept.len()).min(read);
                kept.extend_from_slice(&piece[..room]);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}
