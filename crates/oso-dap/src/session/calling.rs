//! An adapter that connects to oso (ADR 0371), as one that speaks over a socket alone does: the socket
//! it gets, and the wait for its connection.
//!
//! Must not depend on: what is said over the connection; the course begins after this.
//!
//! - The one place of this crate that listens. The socket lies in oso's private directory and is gone
//!   once the adapter is in, or the wait is over.
//! - Who connects is judged by the system's word on the connection ([`ControlListener::accept_below`]),
//!   not by who knows the path.

use std::ffi::OsString;
use std::io;
use std::time::Instant;

use oso_platform::control::{ControlDir, ControlListener, ControlStream, Socket};

use super::Calls;

/// The socket for one adapter, there before it starts.
pub(super) struct Call {
    listener: ControlListener,
}

impl Call {
    /// Listens for the adapter of session `number`.
    pub(super) fn open(calls: &Calls, number: usize) -> io::Result<Self> {
        let dir = match &calls.dir {
            Some(dir) => ControlDir::at(dir)?,
            None => ControlDir::open()?,
        };
        let number = u32::try_from(number).map_err(io::Error::other)?;
        let listener = dir.listen(Socket::Debug(number))?;
        Ok(Self { listener })
    }

    /// The argument that names the socket to the adapter.
    pub(super) fn argument(&self, calls: &Calls) -> OsString {
        let mut argument = OsString::from(calls.argument);
        argument.push(self.listener.socket_path());
        argument
    }

    /// Waits for `adapter`, a process that is not reaped, or one below it. `None` if `stop` said so.
    pub(super) fn wait(
        self,
        adapter: u32,
        until: Instant,
        stop: impl FnMut() -> bool,
    ) -> io::Result<Option<ControlStream>> {
        self.listener.accept_below(adapter, until, stop)
    }
}
