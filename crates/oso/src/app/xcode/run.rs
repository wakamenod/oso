//! Running `xcode-build-server config` (ADR 0346, step 6), on a thread of its own: what must not
//! be where it writes, the start with no shell, its end after 2 minutes or at `C-g`, and the end
//! of what it wrote.
//!
//! Must not depend on: the editor or the UI thread, which only stops a run or ends its group.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_platform::process::{self, Executable, Sink, Source, Spawn};

use super::look::{Project, check};
use crate::git::{Ender, Long, Next, TrustedRoot};

/// The program, a person's to install.
const PROGRAM: &str = "xcode-build-server";
/// The file it writes in the directory it runs in.
const FILE: &str = "buildServer.json";
/// What the source of the program after its release 1.3.0 writes first, then renames.
const FIRST: &str = "buildServer.json.tmp";
/// How long it has: it asks Xcode for the build's settings, which may fetch packages.
pub(super) const LIMIT: Duration = Duration::from_secs(120);
/// How often a run that says nothing is looked at.
const POLL: Duration = Duration::from_millis(50);
/// The most bytes kept of what it writes: their end.
const MAX_OUTPUT: usize = 64 * 1024;
/// The variables it gets on top of the base set: which Xcode is used.
const VARIABLES: [&str; 2] = ["DEVELOPER_DIR", "TOOLCHAINS"];

/// What is bound, once chosen.
#[derive(Clone, Debug)]
pub(super) struct Target {
    /// The directory the project is in.
    pub(super) dir: PathBuf,
    pub(super) project: Project,
    pub(super) scheme: String,
}

/// How a run ended.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Ended {
    /// The file is written.
    Bound,
    /// The file is there already, and nothing ran.
    There,
    /// Why nothing ran.
    NotStarted(String),
    Stopped,
    TimedOut,
    /// It failed, or wrote no file.
    Failed(String),
}

/// How the UI thread ends a run.
#[derive(Default)]
pub(super) struct Handle {
    stopped: AtomicBool,
    ender: Mutex<Option<Ender>>,
}

impl Handle {
    /// Stops it: `SIGTERM` to its group, then `SIGKILL` 5 s later.
    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
    }

    /// Ends its group at oso's exit, waiting for nothing.
    pub(super) fn end(&self) {
        self.stop();
        let ender = self.ender.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ender) = &*ender {
            ender.end();
        }
    }

    fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

/// The program on `PATH`, never one in the project at `root`.
///
/// # Errors
///
/// That it is not there, for a person.
pub(super) fn find(root: &Path) -> Result<Executable, String> {
    Executable::from_path(PROGRAM, Some(root)).map_err(|_| {
        format!("{PROGRAM} is not installed (looked on PATH). It is not part of oso: install it, then try again")
    })
}

/// What is where the program writes: nothing, or its file.
///
/// # Errors
///
/// What it must not write to or through, for a person.
fn there(dir: &Path) -> Result<bool, String> {
    let look = |name: &str| match fs::symlink_metadata(dir.join(name)) {
        Ok(found) => Ok(Some(found)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{name} cannot be looked at: {e}")),
    };
    if look(FIRST)?.is_some() {
        return Err(format!("{FIRST} is in the way: remove it, then try again"));
    }
    match look(FILE)? {
        None => Ok(false),
        Some(found) if found.is_file() => Ok(true),
        Some(_) => Err(format!(
            "{FILE} is a link or no file, so oso does not have it written"
        )),
    }
}

/// Binds `target` with `program`, in the project `trust` stands for, over a file that is there
/// only with `again`; how it ended, and the last lines it wrote.
pub(super) fn run(
    program: &Executable,
    target: &Target,
    trust: &TrustedRoot,
    (again, limit): (bool, Duration),
    handle: &Arc<Handle>,
) -> (Ended, Vec<String>) {
    match there(&target.dir) {
        Ok(true) if !again => return (Ended::There, Vec::new()),
        Ok(_) => {}
        Err(why) => return (Ended::NotStarted(why), Vec::new()),
    }
    if handle.stopped() {
        return (Ended::Stopped, Vec::new());
    }
    let mut long = match start(program, target, trust) {
        Ok(long) => long,
        Err(why) => return (Ended::NotStarted(why), Vec::new()),
    };
    *(handle.ender.lock()).unwrap_or_else(PoisonError::into_inner) = Some(long.ender());
    let begun = Instant::now();
    let mut wrote = Vec::new();
    let mut late = false;
    let status = loop {
        if handle.stopped() || trust.revoked() {
            long.stop();
        } else if begun.elapsed() >= limit {
            late = true;
            long.stop();
        }
        match long.next(POLL) {
            Ok(Next::Out(piece)) => keep_end(&mut wrote, &piece),
            Ok(Next::Quiet) => {}
            Ok(Next::Ended(status)) => break Ok(status),
            Err(e) => break Err(e.to_string()),
        }
    };
    // Reaped: its number may be another's by now.
    *(handle.ender.lock()).unwrap_or_else(PoisonError::into_inner) = None;
    let ended = match status {
        _ if late => Ended::TimedOut,
        _ if long.stopped() => Ended::Stopped,
        Err(why) => Ended::Failed(why),
        Ok(status) if !status.success() => Ended::Failed(status.to_string()),
        Ok(_) => match there(&target.dir) {
            Ok(true) => Ended::Bound,
            _ => Ended::Failed(format!("it wrote no {FILE}")),
        },
    };
    let lines = String::from_utf8_lossy(&wrote);
    (ended, lines.lines().map(str::to_owned).collect())
}

/// Starts `program` for `target`, with no shell, in a process group of its own.
fn start(program: &Executable, target: &Target, trust: &TrustedRoot) -> Result<Long, String> {
    let Target {
        dir,
        project,
        scheme,
    } = target;
    check(&project.name)?;
    check(scheme)?;
    let kind = if project.workspace {
        "-workspace"
    } else {
        "-project"
    };
    let args = ["config", kind, &project.name, "-scheme", scheme].map(OsString::from);
    // The last thing before the start.
    trust.check()?;
    let child = process::spawn(&Spawn {
        executable: program,
        args: &args,
        cwd: Some(dir),
        project: Some(trust.path()),
        inherit: &VARIABLES,
        stdin: Source::Closed,
        stdout: Sink::Piped,
        // Joined, so that its lines come in order; Windows cannot.
        stderr: if cfg!(unix) {
            Sink::Stdout
        } else {
            Sink::Piped
        },
        own_process_group: true,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })
    .map_err(|e| format!("{PROGRAM} could not be started: {e}"))?;
    Long::adopt(child, None).map_err(|e| e.to_string())
}

/// Adds `piece` to `wrote`, which keeps its last [`MAX_OUTPUT`] bytes.
fn keep_end(wrote: &mut Vec<u8>, piece: &[u8]) {
    wrote.extend_from_slice(piece);
    let over = wrote.len().saturating_sub(MAX_OUTPUT);
    wrote.drain(..over);
}

#[cfg(all(test, unix))]
mod tests;
