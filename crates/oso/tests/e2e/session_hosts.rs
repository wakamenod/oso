//! A flow's own runtime directory, and the session hosts in it (ADR 0312, steps 7a and 7b).
//!
//! Must not depend on: the app's internals; this looks at hosts as oso does, through the
//! host's crate, and signals only those it proved.
//!
//! - Each flow that may start a native session has a runtime directory of its own, a short
//!   scratch `XDG_RUNTIME_DIR` that its instances and the hosts they start have: a session
//!   starts through its host on macOS unless `[sessions] host = false`, and the hosts' sockets
//!   are never in the person's control directory, nor is any host of the person's looked at.
//!   The harness fails a flow whose instance has a host with no such directory, and ends it.
//! - A host is proven by oso itself: `oso hosts`, run with the flow's runtime directory, proves
//!   each host before it says anything of it (the process listening on its socket is the one
//!   its name says, and runs the host built beside that oso). A host lets only oso's own code
//!   look, so the harness cannot look itself. Its start time is read before and after, and it
//!   is kept only where both agree.
//! - At the end, each host proven is sent `SIGTERM` through `Carried`, which checks the start
//!   time first; one that runs but is not proven is left alone, and said.

use std::ffi::OsStr;
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use oso_platform::control::{ControlDir, Socket};
use oso_platform::process::{Carried, Executable, Signal, Sink, Source, Spawn, spawn, start_time};

use super::harness::{bin, process_exists, sockets_in};

/// How long a flow waits for what it waits for of a host.
const TIMEOUT: Duration = Duration::from_secs(30);
/// How long a host sent `SIGTERM` at the end has to go.
const GONE_TIMEOUT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(50);

/// A runtime directory of a flow's own, removed at the end with every host proven in it.
/// Made before the flow's instances, so that it goes after them.
pub struct Runtime {
    path: PathBuf,
    /// The oso that proves the hosts in it: the one its instances run.
    oso: PathBuf,
}

/// A session host in a flow's runtime directory, proven, and what `oso hosts` said of it.
#[derive(Debug, Clone)]
pub struct Host {
    pub pid: u32,
    pub started: SystemTime,
    /// The oso that has it, if another has; `None` for one orphaned, or not looked at.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows read it, on macOS")
    )]
    pub owner: Option<u32>,
    /// Its row, after its process ID.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows read it, on macOS")
    )]
    pub about: String,
}

impl Runtime {
    /// A new directory under the temporary one, `0700`, with a short name: a socket's path
    /// has a limit.
    pub fn new() -> Self {
        let temp = fs::canonicalize(std::env::temp_dir()).expect("no temporary directory");
        // The first name of this process's not taken: no flow's directory is another's.
        let path = (0..)
            .map(|n| temp.join(format!("oso-rt-{}-{n}", std::process::id())))
            .find(|path| match fs::create_dir(path) {
                Ok(()) => true,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => false,
                Err(e) => panic!("cannot create the runtime directory: {e}"),
            })
            .expect("a name is free");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
            .expect("cannot set the runtime directory's mode");
        Self {
            path,
            oso: bin(env!("CARGO_BIN_EXE_oso")),
        }
    }

    /// The flow's instances run `oso`, a copy with a host of its own beside it, which proves the
    /// hosts in this directory.
    #[cfg(target_os = "macos")]
    pub fn proven_by(&mut self, oso: PathBuf) {
        self.oso = oso;
    }

    /// The variable an instance is started with to have it.
    pub fn variable(&self) -> (&'static str, &OsStr) {
        ("XDG_RUNTIME_DIR", self.path.as_os_str())
    }

    /// The directory itself, which a restart's new instance inherits.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows use it, on macOS")
    )]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The instances listening in it now, by their IDs.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows use it, on macOS")
    )]
    pub fn instances(&self) -> Vec<u32> {
        self.control().map_or_else(Vec::new, |dir| sockets_in(&dir))
    }

    /// The control directory in it, once an instance has made it.
    fn control(&self) -> Option<ControlDir> {
        let path = self.path.join("oso");
        path.is_dir().then(|| ControlDir::at(path).ok()).flatten()
    }

    /// The hosts whose sockets are in it and that are proven now, each its start time the
    /// same before and after `oso hosts` looked.
    pub fn hosts(&self) -> Vec<Host> {
        let Some(dir) = self.control() else {
            return Vec::new();
        };
        let pids = dir.pids(Socket::Host).unwrap_or_default();
        let before: Vec<(u32, SystemTime)> = (pids.into_iter())
            .filter_map(|pid| Some((pid, start_time(pid).ok()??)))
            .collect();
        if before.is_empty() {
            return Vec::new();
        }
        let listed = self.listed();
        (before.into_iter())
            .filter(|(pid, started)| matches!(start_time(*pid), Ok(Some(now)) if now == *started))
            .filter_map(|(pid, started)| {
                let about = listed.iter().find(|(at, _)| *at == pid)?.1.clone();
                proven(&about).then(|| Host {
                    pid,
                    started,
                    owner: owner(&about),
                    about,
                })
            })
            .collect()
    }

    /// What `oso hosts` prints of the hosts in it: each one's process ID and the rest of its
    /// row. Run with the directory, and no state directory of the person's.
    fn listed(&self) -> Vec<(u32, String)> {
        let oso = Executable::absolute(self.oso.clone()).expect("oso is built");
        let mut child = spawn(&Spawn {
            executable: &oso,
            args: &["hosts".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[
                ("XDG_RUNTIME_DIR", self.path.as_os_str()),
                ("OSO_STATE_DIR", self.path.as_os_str()),
            ],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .expect("cannot start oso hosts");
        let mut printed = String::new();
        let _ = (child.stdout.take().expect("stdout is piped")).read_to_string(&mut printed);
        let _ = child.wait();
        (printed.lines())
            .filter_map(|line| {
                let (pid, about) = line.trim_start().split_once("  ")?;
                Some((pid.parse().ok()?, about.to_owned()))
            })
            .collect()
    }

    /// The hosts proven once `done` says so of them; fails after [`TIMEOUT`].
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows use it, on macOS")
    )]
    pub fn wait_for_hosts(&self, what: &str, done: impl Fn(&[Host]) -> bool) -> Vec<Host> {
        let since = Instant::now();
        loop {
            let hosts = self.hosts();
            if done(&hosts) {
                return hosts;
            }
            assert!(since.elapsed() < TIMEOUT, "{what}: hosts {hosts:?}");
            thread::sleep(POLL);
        }
    }

    /// Kills `host`, proven in this directory, with `SIGKILL`, while it is the process that
    /// started when it was proven: as a crash of the host would end it.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "only the hosted flows use it, on macOS")
    )]
    pub fn kill_host(&self, host: &Host) {
        Carried::new(host.pid, host.started)
            .signal(Signal::Kill)
            .expect("cannot kill the host");
    }
}

impl Drop for Runtime {
    /// Sends each host proven in it `SIGTERM`, waits for it to go, and removes the directory.
    /// A host that runs and is not proven is left alone, and said.
    #[expect(
        clippy::disallowed_macros,
        reason = "a test's output, which `cargo test` captures"
    )]
    fn drop(&mut self) {
        if let Some(dir) = self.control() {
            let hosts = self.hosts();
            for pid in dir.pids(Socket::Host).unwrap_or_default() {
                match hosts.iter().find(|host| host.pid == pid) {
                    Some(host) => {
                        let host = Carried::new(host.pid, host.started);
                        let _ = host.signal(Signal::Terminate);
                        let since = Instant::now();
                        while matches!(host.runs(), Ok(true)) && since.elapsed() < GONE_TIMEOUT {
                            thread::sleep(POLL);
                        }
                    }
                    None if process_exists(pid) => {
                        eprintln!("left the process {pid}: its host socket's, not proven a host");
                    }
                    None => {}
                }
            }
        }
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Whether a row of `oso hosts` says its host was proven: all but one unreachable, whose
/// socket took no connection, and one unverified, which is not the host its socket names or
/// does not run the host's code.
fn proven(about: &str) -> bool {
    !about.starts_with("unreachable") && !about.starts_with("unverified")
}

/// The oso a row says has its host: "another oso's (PID)".
fn owner(about: &str) -> Option<u32> {
    let (_, rest) = about.split_once("another oso's (")?;
    rest.split_once(')')?.0.parse().ok()
}
