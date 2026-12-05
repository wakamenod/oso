//! A run's output as it comes (ADR 0191): a compile's, `je test`'s and `je info`'s, read on
//! jejeje's thread and handed on in whole lines, and the run ended with its whole process group.
//!
//! Must not depend on: the editor or the UI thread.
//!
//! - The run was started in a session of its own, so it leads a process group, and what it
//!   starts (a solution, a compiler's passes) is in it. A run past its limit, or stopped (a new
//!   test, oso's exit), ends with its whole group: `SIGKILL` to the group, then the run.
//! - Once the run itself exits, what it left in its group is ended too, before it is reaped, so
//!   that the group's ID is still its own: a solution's leftover child is not left running, nor
//!   holding the output open.
//! - Its output goes on at most every [`TICK`], in whole lines; its standard error, at most
//!   [`MAX_ERROR`] bytes of it, after its standard output.

use std::io::Read;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use oso_platform::process::{Child, Signal};

use super::results::{Chunk, Lines};

/// How often what came is handed on, and the stop asked looked at.
#[cfg(not(test))]
const TICK: Duration = Duration::from_millis(50);
/// How often what came is handed on in a test, where a long output's chunks each wait a tick.
#[cfg(test)]
const TICK: Duration = Duration::from_millis(5);
/// How long the output is still read once the run and its group have ended.
const DRAIN: Duration = Duration::from_secs(2);
/// The most bytes of standard error kept.
const MAX_ERROR: usize = 64 * 1024;
/// The most bytes handed on at a tick.
pub(super) const MAX_CHUNK: usize = 64 * 1024;
/// The most pieces read and not yet taken.
const QUEUED: usize = 16;
/// The most bytes read at a time.
const PIECE: usize = 64 * 1024;

/// How a run ended.
#[derive(Debug)]
pub(super) enum Ended {
    /// It exited, with the first line of what it wrote to standard error, cleaned.
    Exited { status: ExitStatus, error: String },
    /// It went past its limit, and was ended with its group.
    TimedOut,
    /// It was asked to stop, and was ended with its group.
    Stopped,
    /// It could not be read or waited for.
    Failed(String),
}

/// Reads `child`'s output into `lines`, handing each chunk of whole lines to `send`, until it
/// ends, goes past `limit` or `stop` is set; then ends what is left of its group and reaps it.
pub(super) fn stream(
    child: Child,
    limit: Duration,
    stop: &AtomicBool,
    lines: &mut Lines,
    send: &mut dyn FnMut(Chunk),
) -> Ended {
    run(child, limit, stop, lines, send, true)
}

/// Reads `child`'s output into `lines` as [`stream`] does, but gives it whole once the run
/// ended, with no tick between pieces: for a run whose output only a job reads, as
/// `je contests`'.
pub(super) fn collect(
    child: Child,
    limit: Duration,
    stop: &AtomicBool,
    lines: &mut Lines,
) -> (Ended, Chunk) {
    let mut whole = Chunk::default();
    let ended = run(
        child,
        limit,
        stop,
        lines,
        &mut |chunk| whole.extend(chunk),
        false,
    );
    (ended, whole)
}

/// [`stream`], its pieces handed on a tick's share at a time if `paced`, else all at its end.
fn run(
    mut child: Child,
    limit: Duration,
    stop: &AtomicBool,
    lines: &mut Lines,
    send: &mut dyn FnMut(Chunk),
    paced: bool,
) -> Ended {
    let deadline = Instant::now() + limit;
    let (pieces, error) = match readers(&mut child) {
        Ok(readers) => readers,
        Err(why) => {
            end(&mut child);
            return Ended::Failed(why.to_owned());
        }
    };
    let mut pending = Chunk::default();
    let mut last_sent = Instant::now();
    // Once the run has exited: until when its output is still read.
    let mut draining: Option<Instant> = None;
    let ended = loop {
        if stop.load(Ordering::Relaxed) {
            break Some(Ended::Stopped);
        }
        let now = Instant::now();
        if draining.is_none() && now >= deadline {
            break Some(Ended::TimedOut);
        }
        match pieces.recv_timeout(TICK) {
            Ok(piece) => pending.extend(lines.feed(&piece)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break None,
        }
        // A tick's share at most, so that the UI thread adds little at a time; unpaced, all at
        // the end.
        if paced && !pending.is_empty() && last_sent.elapsed() >= TICK {
            send(pending.split_front(MAX_CHUNK));
            last_sent = Instant::now();
        }
        match draining {
            Some(until) if Instant::now() >= until => break None,
            Some(_) => {}
            // It exited: what it left in its group goes, which may hold the output open.
            None if child.exited().unwrap_or(true) => {
                let _ = child.signal_group(Signal::Kill);
                draining = Some(Instant::now() + DRAIN);
            }
            None => {}
        }
    };
    let stopped = matches!(ended, Some(Ended::Stopped));
    if ended.is_some() {
        end(&mut child);
        // What it wrote up to its end, as far as it came within the drain's time: a process
        // that left its group may write for ever. A stopped run's is never shown.
        let until = Instant::now() + if stopped { TICK } else { DRAIN };
        while let Ok(piece) = pieces.recv_timeout(Duration::from_millis(10)) {
            if !stopped {
                pending.extend(lines.feed(&piece));
            }
            if Instant::now() >= until {
                break;
            }
        }
    }
    if stopped {
        return Ended::Stopped;
    }
    pending.extend(lines.finish());
    let error = error.recv_timeout(DRAIN).unwrap_or_default();
    let mut errors = lines.rest();
    pending.extend(errors.feed(&error));
    pending.extend(errors.finish());
    // The rest, a tick's share at a time, unless a stop comes meanwhile; unpaced, at once.
    if !paced && !pending.is_empty() {
        send(std::mem::take(&mut pending));
    }
    while !pending.is_empty() && !stop.load(Ordering::Relaxed) {
        let sleep = TICK.saturating_sub(last_sent.elapsed());
        thread::sleep(sleep);
        send(pending.split_front(MAX_CHUNK));
        last_sent = Instant::now();
    }
    if let Some(ended) = ended {
        return ended;
    }
    let _ = child.signal_group(Signal::Kill);
    match child.wait() {
        Ok(status) => Ended::Exited {
            status,
            error: first_line(&error),
        },
        Err(e) => Ended::Failed(format!("it could not be waited for: {e}")),
    }
}

/// What a reader thread hands on.
type Pieces = mpsc::Receiver<Vec<u8>>;

/// Starts the threads that read `child`'s output, a piece at a time, and its errors, whole
/// within [`MAX_ERROR`].
fn readers(child: &mut Child) -> Result<(Pieces, Pieces), &'static str> {
    let (Some(stdout), stderr) = (child.stdout.take(), child.stderr.take()) else {
        return Err("its output could not be read");
    };
    // Bounded, so that a run that writes faster than its lines are read waits on its pipe.
    let (sent, pieces) = mpsc::sync_channel(QUEUED);
    thread::Builder::new()
        .name("oso-jejeje-read".into())
        .spawn(move || read_pieces(stdout, &sent))
        .map_err(|_| "its output could not be read")?;
    let (sent_error, error) = mpsc::channel();
    if let Some(mut stderr) = stderr {
        thread::Builder::new()
            .name("oso-jejeje-error".into())
            .spawn(move || {
                let mut kept = Vec::new();
                let mut piece = vec![0; PIECE];
                while let Ok(n @ 1..) = stderr.read(&mut piece) {
                    let room = MAX_ERROR.saturating_sub(kept.len()).min(n);
                    kept.extend_from_slice(&piece[..room]);
                }
                let _ = sent_error.send(kept);
            })
            .map_err(|_| "its errors could not be read")?;
    }
    Ok((pieces, error))
}

/// The first line of `error` with words, cleaned as the float shows it.
fn first_line(error: &[u8]) -> String {
    let text = String::from_utf8_lossy(error);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    crate::git::printable(
        &super::results::without_colours(line.unwrap_or_default()),
        300,
    )
}

/// Ends `child` and its group at once, and reaps it.
fn end(child: &mut Child) {
    let _ = child.signal_group(Signal::Kill);
    let _ = child.kill();
    let _ = child.wait();
}

/// Sends what `from` gives, a piece at a time, until it ends or nothing takes it.
fn read_pieces(mut from: impl Read, sent: &mpsc::SyncSender<Vec<u8>>) {
    let mut piece = vec![0; PIECE];
    while let Ok(n @ 1..) = from.read(&mut piece) {
        if sent.send(piece[..n].to_vec()).is_err() {
            return;
        }
    }
}

#[cfg(test)]
#[path = "stream_tests.rs"]
pub(super) mod tests;
