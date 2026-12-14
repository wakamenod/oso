//! A host's start (ADR 0312, section 2): the start oso sends on the inherited connection, the
//! socket in oso's private directory, and `claude`, spawned at once.
//!
//! Must not depend on: `serve`; it starts, and keeps nothing.
//!
//! - The start is the first frame on descriptor 3, within [`QUIET_PEER`].
//! - The socket is `<pid>-host.sock` in oso's private directory, the one oso's environment
//!   names (`ControlDir::open`), bound before the sandbox.
//! - `claude` runs in a process group of its own, with oso's environment by value on top of
//!   the base set, its arguments never logged: they can carry what the person wrote.

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use oso_platform::control::{ControlDir, ControlListener, ControlStream, Socket};
use oso_platform::process::{Child, Executable, Sink, Source, Spawn, spawn, start_time};

use crate::limits::QUIET_PEER;
use crate::wire::{Refusal, Spec, ToHost, common_version, read_frame, start_versions};

/// What a start gives the host to run with.
pub(crate) struct Started {
    pub(crate) child: Child,
    /// `claude`'s start, in nanoseconds since the Unix epoch; 0 if the system did not say.
    pub(crate) started_ns: u64,
    pub(crate) listener: ControlListener,
}

/// Reads the start from `first`, the inherited connection. Refused as [`Refusal::Version`] if
/// it leads with versions this build does not share, whatever follows them; as
/// [`Refusal::Malformed`] if the first frame is not a whole start.
pub(crate) fn read_start(first: &mut ControlStream) -> Result<Spec, Refusal> {
    first
        .set_read_timeout(Some(QUIET_PEER))
        .map_err(|_| Refusal::Malformed)?;
    let body = read_frame(first).ok().flatten().ok_or(Refusal::Malformed)?;
    first
        .set_read_timeout(None)
        .map_err(|_| Refusal::Malformed)?;
    if start_versions(&body).is_some_and(|versions| common_version(versions).is_none()) {
        return Err(Refusal::Version);
    }
    match ToHost::from_body(&body) {
        Ok(ToHost::Start(spec)) => Ok(spec),
        _ => Err(Refusal::Malformed),
    }
}

/// Binds the host's socket and spawns `claude` as `spec` says.
///
/// # Errors
///
/// What failed: the private directory, the socket, or the spawn.
pub(crate) fn start(spec: &Spec) -> io::Result<Started> {
    let listener = ControlDir::open()?.listen(Socket::Host)?;
    let program = Executable::absolute(PathBuf::from(OsString::from_vec(spec.program.clone())))?;
    let args: Vec<OsString> = spec
        .args
        .iter()
        .map(|arg| OsString::from_vec(arg.clone()))
        .collect();
    let set: Vec<(&str, &OsStr)> = spec
        .env
        .iter()
        .map(|(name, value)| (name.as_str(), OsStr::from_bytes(value)))
        .collect();
    let child = spawn(&Spawn {
        executable: &program,
        args: &args,
        cwd: Some(Path::new(OsStr::from_bytes(&spec.cwd))),
        project: None,
        inherit: &[],
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: true,
        own_session: false,
        set: &set,
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })?;
    let started_ns = start_time(child.id())
        .ok()
        .flatten()
        .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
        .and_then(|since| u64::try_from(since.as_nanos()).ok())
        .unwrap_or(0);
    Ok(Started {
        child,
        started_ns,
        listener,
    })
}
