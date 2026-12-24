//! The thread that reads a connection's lines, one ahead and no more.
//!
//! Must not depend on: what a line says; it only finds where each ends.

use std::io::{self, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;

use oso_platform::control::ControlStream;

use super::super::wire::{MAX_LINE, read_line_within};
use super::{POLL, Shared};

/// What the reading thread finds.
pub(super) enum Line {
    Text(String),
    TooLong,
    End,
}

/// Reads lines on a thread of its own, so that a connection waiting for the person still
/// notices its client going. It ends, at its next look, once `cut` is set.
pub(super) fn spawn_reader(
    stream: ControlStream,
    shared: Arc<Shared>,
    cut: Arc<AtomicBool>,
) -> io::Result<mpsc::Receiver<Line>> {
    // One line ahead, and no more: a client that sends faster waits, and holds no memory.
    let (lines, received) = mpsc::sync_channel(1);
    let mut reader = BufReader::new(stream);
    thread::Builder::new()
        .name("oso-agent-read".into())
        .spawn(move || {
            let mut line = Vec::new();
            loop {
                if shared.stop.load(Ordering::Acquire) || cut.load(Ordering::Acquire) {
                    let _ = lines.send(Line::End);
                    return;
                }
                // A part of a line read before a timeout stays in `line`.
                let found = match read_line_within(&mut reader, &mut line, POLL) {
                    Ok(0) => Line::End,
                    Ok(_) if line.last() != Some(&b'\n') && line.len() > MAX_LINE => Line::TooLong,
                    Ok(_) if line.last() != Some(&b'\n') => {
                        // The client closed after a last line with no newline.
                        let text = String::from_utf8_lossy(&line).trim().to_owned();
                        if !text.is_empty() {
                            let _ = lines.send(Line::Text(text));
                        }
                        Line::End
                    }
                    Ok(_) => {
                        let text = String::from_utf8_lossy(&line).trim().to_owned();
                        line.clear();
                        if text.is_empty() {
                            continue;
                        }
                        Line::Text(text)
                    }
                    Err(e)
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        continue;
                    }
                    Err(_) => Line::End,
                };
                let end = !matches!(found, Line::Text(_));
                if lines.send(found).is_err() || end {
                    return;
                }
            }
        })?;
    Ok(received)
}
