//! Writing what is queued for the program (ADR 0120): replies between input chunks, never
//! inside one, a look at the PTY's flags before each chunk, so that what is typed at a password
//! prompt is seen as such before it goes, and bytes sent unless the program is busy dropped on
//! that look (ADR 0202).
//!
//! Must not depend on: the engine; the thread encoded the input before it was queued.

use std::io;
use std::time::Instant;

use super::{Running, keep};
use crate::event::{Busy, Event};

/// A chunk of input queued, and whether it goes only while the program is not busy
/// (`Terminal::send_unless_busy`).
pub(super) struct Chunk {
    pub(super) bytes: Vec<u8>,
    pub(super) unless_busy: bool,
}

impl Running<'_> {
    /// Writes until the PTY would block. Replies go between input chunks, whole, never inside
    /// one: a reply inside a paste would split its bracket and let its lines run.
    pub(super) fn write(&mut self) -> io::Result<()> {
        loop {
            if self.written == 0 && !self.replies.is_empty() {
                let Some(n) = written(self.master.write(&self.replies))? else {
                    return Ok(());
                };
                drop(self.replies.drain(..n));
                continue;
            }
            let Some(chunk) = self.input.front() else {
                return Ok(());
            };
            // A write of nothing returns 0, which `written` reads as "would block".
            if chunk.bytes.is_empty() {
                self.input.pop_front();
                continue;
            }
            // What is typed at a password prompt is seen as such, before it goes.
            if self.written == 0 {
                self.echo.activity(Instant::now());
                self.look();
                // Bytes sent unless the program is busy go on this look, made just now.
                if let Some(busy) = self.busy()
                    && let Some(chunk) = self.input.pop_front_if(|chunk| chunk.unless_busy)
                {
                    self.channels.shared.release(chunk.bytes.len());
                    keep(Event::NotSent(busy), &mut self.next);
                    self.changed = true;
                    continue;
                }
            }
            let Some(chunk) = self.input.front() else {
                return Ok(());
            };
            let Some(n) = written(self.master.write(&chunk.bytes[self.written..]))? else {
                return Ok(());
            };
            self.written += n;
            self.channels.shared.release(n);
            if self.written == chunk.bytes.len() {
                self.input.pop_front();
                self.written = 0;
            }
        }
    }

    /// What the last look saw keep the program from bytes sent unless it is busy: a password
    /// prompt, seen now or since the last snapshot, or a failed look, else a job in the
    /// foreground.
    fn busy(&self) -> Option<Busy> {
        if self.echo.echo_off() {
            Some(Busy::Password)
        } else if self.job.seen {
            Some(Busy::Job)
        } else {
            None
        }
    }
}

/// How many bytes a write took: `None` when the PTY would block, or took none.
pub(super) fn written(result: io::Result<usize>) -> io::Result<Option<usize>> {
    match result {
        Ok(0) => Ok(None),
        Ok(n) => Ok(Some(n)),
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(Some(0)),
        Err(e) => Err(e),
    }
}
