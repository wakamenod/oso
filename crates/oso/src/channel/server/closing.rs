//! How a connection of the channel ends, however its serving returns: the client reads the
//! end, its reading thread is cut, and the UI hears that an admitted connection went.
//!
//! Must not depend on: what the connection said; it only ends it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use oso_platform::control::ControlStream;

use super::{Connection, Event, Request};

/// Ends a connection however `serve` returns: the client reads the end at once, its reading
/// thread ends at its next look, and the UI hears that an admitted connection went.
pub(super) struct Closing<'a, S: Fn(Request) -> bool> {
    pub(super) stream: ControlStream,
    /// Ends the reading thread, which reads on this end. A shutdown of both halves could leave
    /// it waiting on macOS, with its timeout cleared (ADR 0312, "A reader on its own end").
    pub(super) cut: Arc<AtomicBool>,
    pub(super) connection: Connection,
    pub(super) admitted: bool,
    pub(super) send: &'a S,
}

impl<S: Fn(Request) -> bool> Drop for Closing<'_, S> {
    fn drop(&mut self) {
        self.cut.store(true, Ordering::Release);
        self.stream.shutdown_write();
        if self.admitted {
            (self.send)(Request {
                connection: self.connection,
                event: Event::Gone,
                reply: None,
            });
        }
    }
}
