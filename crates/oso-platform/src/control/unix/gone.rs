//! Listening under the name of a process that has gone (ADR 0341, step 7.4).
//!
//! Must not depend on: which program had the name, or what is said on the socket.

use std::io;

use super::{ControlDir, ControlListener, Socket};

impl ControlDir {
    /// Listens on `socket` under the name of the process `pid`, which has gone, so that what knows only
    /// that name finds this process there (ADR 0341, step 7.4). **The caller has looked that no process has
    /// that ID,** as the name may be its own. The dev socket goes only by its own process's name.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidInput`] for the dev socket and for this process's own ID;
    /// [`io::ErrorKind::AlreadyExists`] if one listens there.
    pub fn listen_for_gone(&self, socket: Socket, pid: u32) -> io::Result<ControlListener> {
        if socket == Socket::Dev || pid == std::process::id() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        self.listen_as(socket, pid)
    }
}
