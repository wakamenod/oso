//! A helper process as the client holds it (ADR 0231, ADR 0251): starting it with its mapping and
//! its channel, and sending it the mapping and each request's file, as each system passes them.
//!
//! Must not depend on: the worker's loop, the viewer's state or the replies' checks; it starts
//! one helper and sends what it is given.
//!
//! - On Unix the helper gets one end of a control stream's pair as its descriptor 3, and each
//!   file or the mapping goes beside a message.
//! - On Windows `spawn_sandboxed` starts it in its AppContainer, with mitigations, in a job
//!   whose memory limit is [`Bounds::memory`]. The mapping and each file are duplicated into it
//!   at the moment they are sent, so a request replaced in the queue sends nothing.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::sync::mpsc::{self, Receiver};

use oso_platform::process::{Child, Executable};
use oso_platform::shared_map::SharedMap;

use super::{Bounds, read_replies};
use crate::channel::Channel;
use crate::limits;
use crate::message::{Reply, Request};

/// A helper that is started: its process, the channel to it, the mapping it writes, and the
/// replies its reader thread has read.
pub(super) struct Helper {
    pub(super) child: Child,
    pub(super) channel: Channel,
    pub(super) map: SharedMap,
    pub(super) replies: Receiver<io::Result<Reply>>,
}

impl Drop for Helper {
    /// Killed and reaped: no helper outlives the one oso holds. Neither does anything once
    /// it has been waited for.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Helper {
    /// Starts `program` with `args`, its mapping made and a thread reading its replies.
    pub(super) fn start(
        program: &Executable,
        args: &[OsString],
        bounds: Bounds,
    ) -> io::Result<Self> {
        let map = SharedMap::create(limits::MAP_LEN)?;
        let (child, channel) = launch(program, args, bounds)?;
        let reader = reader(&channel)?;
        let (sender, replies) = mpsc::channel();
        let helper = Self {
            child,
            channel,
            map,
            replies,
        };
        std::thread::Builder::new()
            .name("oso-view-replies".into())
            .spawn(move || read_replies(&reader, &sender))?;
        Ok(helper)
    }
}

/// The helper's process and oso's end of its channel.
#[cfg(unix)]
fn launch(
    program: &Executable,
    args: &[OsString],
    _bounds: Bounds,
) -> io::Result<(Child, Channel)> {
    use std::os::fd::AsFd;

    use oso_platform::control::ControlStream;
    use oso_platform::process::{PassedFd, Sink, Source, Spawn, spawn};

    let (ours, theirs) = ControlStream::pair()?;
    let child = spawn(&Spawn {
        executable: program,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })?;
    Ok((child, Channel::new(ours)))
}

/// Another end of `channel`, for the thread that reads the replies.
#[cfg(unix)]
fn reader(channel: &Channel) -> io::Result<Channel> {
    Ok(Channel::new(channel.stream().try_clone()?))
}

#[cfg(unix)]
impl Helper {
    /// Sends the first message, with the mapping.
    pub(super) fn send_hello(&self, hello: &Request) -> io::Result<()> {
        use std::os::fd::AsFd;
        self.channel.send_request(hello, self.map.as_fd())
    }

    /// Sends `request` with `file`.
    pub(super) fn send(&self, request: &Request, file: &File) -> io::Result<()> {
        use std::os::fd::AsFd;
        self.channel.send_request(request, file.as_fd())
    }
}

/// The helper's process, in its sandbox, and oso's end of its channel.
#[cfg(windows)]
fn launch(program: &Executable, args: &[OsString], bounds: Bounds) -> io::Result<(Child, Channel)> {
    use oso_platform::process::{SandboxedSpawn, spawn_sandboxed};

    let sandboxed = spawn_sandboxed(&SandboxedSpawn {
        executable: program,
        args,
        memory_limit: usize::try_from(bounds.memory).unwrap_or(usize::MAX),
    })?;
    let channel = Channel::new(sandboxed.pipe.from_child, sandboxed.pipe.to_child);
    Ok((sandboxed.child, channel))
}

/// Another end of `channel`, for the thread that reads the replies.
#[cfg(windows)]
fn reader(channel: &Channel) -> io::Result<Channel> {
    channel.try_clone()
}

#[cfg(windows)]
impl Helper {
    /// Sends the first message, with the mapping duplicated into the helper.
    pub(super) fn send_hello(&self, hello: &Request) -> io::Result<()> {
        use std::os::windows::io::AsHandle;
        let section = self.map.send_to(self.child.as_handle())?;
        self.channel.send_request(hello, section)
    }

    /// Sends `request` with `file` duplicated into the helper, read-only.
    pub(super) fn send(&self, request: &Request, file: &File) -> io::Result<()> {
        use std::os::windows::io::AsHandle;
        let handle = oso_platform::helper_pipe::send_file(self.child.as_handle(), file)?;
        self.channel.send_request(request, handle)
    }
}
