//! A long-lived reader of a connection, and the cut that ends it (ADR 0312, "Reading a
//! connection", as amended).
//!
//! Must not depend on: the protocol spoken over the connection; it never interprets the bytes
//! it reads.
//!
//! macOS sometimes does not wake a read already waiting when the connection is shut down while
//! a write into it races the shutdown. When the other end is shut down, a read begun afterwards
//! sees the end, so a reader that waits at most a while per read and reads again sees it soon.
//! When this end is shut down both ways, the read's timeout is cleared as well, and the read may
//! wait on with none: a reader on this end is ended by a [`Cut`] instead, which shuts down only
//! this end's writing, which keeps the timeout, and marks the reader cut, which it looks at
//! before each read.

use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::ControlStream;

/// A connection's reader that reads again when a read times out, so that no timeout reaches the
/// caller and a frame or line begun is read whole. It ends when the other end ends the
/// connection, on an error, or once its [`Cut`] is cut: at the next timeout at the latest.
#[derive(Debug)]
pub struct Rereading {
    stream: ControlStream,
    cut: Arc<AtomicBool>,
}

/// Ends a [`Rereading`] from another thread, and tells the other end that this one is done.
#[derive(Debug, Clone)]
pub struct Cut {
    stream: Arc<ControlStream>,
    cut: Arc<AtomicBool>,
}

impl ControlStream {
    /// A reader of this connection, on a handle of its own, that waits at most `every` per read
    /// before it reads again, and the cut that ends it.
    ///
    /// # Errors
    ///
    /// What cloning the connection or setting the read timeout said.
    pub fn rereading(&self, every: Duration) -> io::Result<(Rereading, Cut)> {
        let reading = self.try_clone()?;
        reading.set_read_timeout(Some(every))?;
        let cut = Arc::new(AtomicBool::new(false));
        let cutting = Cut {
            stream: Arc::new(self.try_clone()?),
            cut: Arc::clone(&cut),
        };
        Ok((
            Rereading {
                stream: reading,
                cut,
            },
            cutting,
        ))
    }
}

impl Read for Rereading {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use io::ErrorKind::{TimedOut, WouldBlock};
        loop {
            if self.cut.load(Ordering::Acquire) {
                return Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "the reading was cut",
                ));
            }
            match self.stream.read(buf) {
                Err(e) if matches!(e.kind(), WouldBlock | TimedOut) => {}
                read => return read,
            }
        }
    }
}

impl Cut {
    /// Ends the reader: a read under way ends at its next timeout, or at once if bytes or the
    /// other end's end come first, and every later read fails. The other end reads the end of
    /// this one's writing. Reads on other handles of this end are not touched.
    pub fn cut(&self) {
        self.cut.store(true, Ordering::Release);
        self.stream.shutdown_write();
    }
}

#[cfg(all(test, unix))]
mod tests;
