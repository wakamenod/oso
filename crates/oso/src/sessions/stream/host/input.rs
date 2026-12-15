//! `claude`'s input through its host (ADR 0312, step 3b): each whole line written goes as one
//! input frame, and its end closes `claude`'s input.
//!
//! Must not depend on: the connection; the frames go to the thread that writes them.

use std::io::{self, Write};
use std::sync::mpsc::Sender;

use oso_session_host::limits::MAX_LINE;
use oso_session_host::wire::ToHost;

/// `claude`'s input through the host: each whole line written goes as one input frame, and
/// its end closes `claude`'s input.
pub(super) struct Input {
    pub(super) frames: Sender<Vec<u8>>,
    /// What was written of the line under way.
    pub(super) line: Vec<u8>,
}

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for piece in bytes.split_inclusive(|byte| *byte == b'\n') {
            let (text, whole) = match piece.strip_suffix(b"\n") {
                Some(text) => (text, true),
                None => (piece, false),
            };
            if self.line.len() + text.len() > MAX_LINE {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "a line over the host's limit",
                ));
            }
            self.line.extend_from_slice(text);
            if whole {
                let line = std::mem::take(&mut self.line);
                (self.frames.send(ToHost::Input(line).to_bytes()))
                    .map_err(|_| io::Error::from(io::ErrorKind::BrokenPipe))?;
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.frames.send(ToHost::CloseInput.to_bytes());
    }
}
