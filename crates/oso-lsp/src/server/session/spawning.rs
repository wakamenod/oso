//! The start of a server's process, and the end of one whose start went no further (ADR 0138).
//!
//! Must not depend on: the session or its run; the session starts the pipes' threads.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io;

use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};

use super::super::Start;

/// Starts the server's process at `start`'s root, with its pipes and in a process group of its
/// own, where Unix has one, with the variables of `set` over those it inherits, and `lock` as its
/// descriptor 3. If `start` says so it finds no program by its name.
pub(super) fn spawn_server(
    start: &Start,
    executable: &Executable,
    args: &[OsString],
    set: &[(String, OsString)],
    lock: Option<&File>,
) -> io::Result<process::Child> {
    #[cfg(unix)]
    let pass_fd = lock.map(|lock| process::PassedFd::new(std::os::fd::AsFd::as_fd(lock)));
    // Only Unix passes one.
    #[cfg(not(unix))]
    let pass_fd = lock.and(None);
    let inherit: Vec<&str> = start.inherit.iter().map(String::as_str).collect();
    let set: Vec<(&str, &OsStr)> = (set.iter())
        .map(|(name, value)| (name.as_str(), value.as_os_str()))
        .collect();
    let spawn = if start.finds_no_programs {
        process::spawn_finding_no_programs
    } else {
        process::spawn
    };
    spawn(&Spawn {
        executable,
        args,
        cwd: Some(&start.root),
        project: Some(&start.root),
        inherit: &inherit,
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: cfg!(unix),
        own_session: false,
        set: &set,
        terminal: None,
        pass_fd,
        args_logged: true,
    })
}

/// Ends a child whose start went no further, and waits for it.
pub(super) fn reap(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}
