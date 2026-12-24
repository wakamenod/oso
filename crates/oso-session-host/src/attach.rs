//! oso's side of an attach (ADR 0312, section 4): the hosts in oso's private directory, and
//! attaching one. oso proves the host before it says anything, then says its hello and reads
//! the host's. Or it only looks (step 6a): the host says what it is, and closes.
//!
//! Must not depend on: `serve`: this is the client, in oso's process, and no host runs there.
//!
//! - The host is proven as it proves oso (`proof`): the process listening is the one its socket
//!   names, and it runs the host's executable beside oso's, signed as oso is, or, signed ad hoc,
//!   that very file, which only the person and root can change. Same user is the socket's own
//!   check.
//! - Each step has [`QUIET_PEER`]: a host that does not answer in time is not attached.
//! - Once attached the connection is oso's, its timeouts its own to set. Its first frames are
//!   the host's replay (section 4), which this module does not read.

use std::io;
use std::path::Path;

use oso_platform::control::{ControlDir, ControlStream, Socket};

use crate::limits::QUIET_PEER;
use crate::proof::{self, runs};
use crate::wire::{Attach, FromHost, Hello, Looked, Refusal, ToHost, read_frame, write_frame};

#[cfg(test)]
mod tests;

/// A host attached: its process ID, its hello, and the connection, now oso's.
#[derive(Debug)]
pub struct Attached {
    pub pid: u32,
    pub hello: Hello,
    pub connection: ControlStream,
}

/// Why a host was not attached.
#[derive(Debug)]
pub enum NotAttached {
    /// Its socket did not take the connection: the host has gone, or it is not there.
    Unreachable(io::Error),
    /// The process listening is not the host its socket names, or does not run the host's code.
    Unproven,
    /// The process listening is the one its socket names, but the file its program started from
    /// was replaced or removed since, so whether it runs the host's code cannot be told: as
    /// little proven as [`NotAttached::Unproven`].
    Replaced,
    /// The host refused: another owner has it, another state directory's, no version shared.
    Refused(Refusal),
    /// It answered with neither a hello nor a refusal, or not within [`QUIET_PEER`].
    Malformed,
}

/// The process IDs of the hosts in oso's private directory, whether or not each runs still.
///
/// # Errors
///
/// If the directory is not there, or cannot be read.
pub fn hosts() -> io::Result<Vec<u32>> {
    ControlDir::open_existing()?.pids(Socket::Host)
}

/// Attaches the host with process ID `pid`, which must run `program`, the host's executable
/// beside oso's, saying `attach`.
///
/// # Errors
///
/// Why it was not attached.
pub fn attach(pid: u32, attach: Attach, program: &Path) -> Result<Attached, NotAttached> {
    let dir = ControlDir::open_existing().map_err(NotAttached::Unreachable)?;
    attach_in(&dir, pid, attach, program)
}

/// [`attach`], in `dir`.
pub(crate) fn attach_in(
    dir: &ControlDir,
    pid: u32,
    attach: Attach,
    program: &Path,
) -> Result<Attached, NotAttached> {
    let mut connection = proven(dir, pid, program)?;
    match say_first(&mut connection, &ToHost::Hello(attach))? {
        Ok(FromHost::Hello(hello)) => {
            connection
                .set_read_timeout(None)
                .map_err(|_| NotAttached::Malformed)?;
            Ok(Attached {
                pid,
                hello,
                connection,
            })
        }
        Ok(FromHost::Refused(why)) => Err(NotAttached::Refused(why)),
        _ => Err(NotAttached::Malformed),
    }
}

/// Looks at the host with process ID `pid`, which must run `program`, the host's executable
/// beside oso's, speaking `versions`: what it is. It stays as it was: owned or orphaned, its
/// orphan timeout running on.
///
/// # Errors
///
/// Why it did not say. A host of version 1 refuses a look as
/// [`Refusal::Malformed`], as it does a frame it does not know.
pub fn look(pid: u32, versions: (u32, u32), program: &Path) -> Result<Looked, NotAttached> {
    let dir = ControlDir::open_existing().map_err(NotAttached::Unreachable)?;
    look_in(&dir, pid, versions, program)
}

/// [`look`], in `dir`.
pub(crate) fn look_in(
    dir: &ControlDir,
    pid: u32,
    versions: (u32, u32),
    program: &Path,
) -> Result<Looked, NotAttached> {
    let mut connection = proven(dir, pid, program)?;
    match say_first(&mut connection, &ToHost::Look { versions })? {
        Ok(FromHost::Looked(looked)) => Ok(looked),
        Ok(FromHost::Refused(why)) => Err(NotAttached::Refused(why)),
        _ => Err(NotAttached::Malformed),
    }
}

/// A connection to host `pid` in `dir`, proven to be its, and to run `program`.
fn proven(dir: &ControlDir, pid: u32, program: &Path) -> Result<ControlStream, NotAttached> {
    // Before the connection: from then on the host waits only [`QUIET_PEER`] for oso's first frame,
    // which comes after the proof.
    let own = proof::own().ok_or(NotAttached::Unproven)?;
    let (_, connection) = dir
        .connect(Socket::Host, Some(pid))
        .map_err(NotAttached::Unreachable)?;
    let listening = connection.peer().process.map(|process| process.pid());
    if listening != Some(pid) {
        return Err(NotAttached::Unproven);
    }
    match runs(&connection, program, own) {
        Ok(()) => Ok(connection),
        Err(proof::Unproven::Replaced) => Err(NotAttached::Replaced),
        Err(proof::Unproven::Other) => Err(NotAttached::Unproven),
    }
}

/// Says `first` on `connection` and reads the host's answer, each within [`QUIET_PEER`].
fn say_first(
    connection: &mut ControlStream,
    first: &ToHost,
) -> Result<io::Result<FromHost>, NotAttached> {
    connection
        .set_read_timeout(Some(QUIET_PEER))
        .and_then(|()| connection.set_write_timeout(Some(QUIET_PEER)))
        .map_err(|_| NotAttached::Malformed)?;
    write_frame(connection, &first.to_bytes()).map_err(|_| NotAttached::Malformed)?;
    let body = (read_frame(connection).ok().flatten()).ok_or(NotAttached::Malformed)?;
    Ok(FromHost::from_body(&body))
}
