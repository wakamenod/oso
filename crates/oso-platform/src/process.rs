//! Spawning child processes: the only place allowed to (ADR 0010, ADR 0047).
//!
//! Must not depend on: `control` or `text`, or any idea of what is being run;
//! callers decide that and name the extra variables a program needs.
//!
//! - An executable comes from an absolute path, or from `PATH` without the
//!   current directory, the project and any relative or missing entry, so a
//!   repository cannot put a program of its own on the search path. One child has its own
//!   directory in a trusted project first there ([`Executable::with_its_directory_first`], ADR 0378).
//! - A child gets an environment built from an allowlist, plus variables the
//!   caller sets by value. Anything else, such as `LD_PRELOAD`, `DYLD_*` or an
//!   API token, stays behind.
//! - Standard input is closed, unless the caller pipes it ([`Source::Piped`]) or the child
//!   runs in a terminal ([`pty`]).
//! - On Unix, standard error may join standard output's pipe ([`Sink::Stdout`]), so that the
//!   two read as one stream in the order written: a shell command's (ADR 0261).
//! - A caller can ask for a process group of its own, so that Ctrl-C leaves it, and then end
//!   the group, with what the child started in it ([`Child::signal_group`]).
//! - Every spawn is logged, with the names of the variables but not their
//!   values.
//! - [`account_shell`] reads the account's login shell from the user database.
//! - [`start_time`] says when a process started, by its ID (ADR 0121), and [`start_and_group`] also
//!   which process group it is in (ADR 0360).
//! - [`Carried`] is a process this one did not start, known by its ID and when it started:
//!   a native session's `claude` handed over at `oso-restart`, which it looks at and signals
//!   only while that process still has the start it had (ADR 0281).
//! - [`terminate_parent`] asks this process's own parent to end, only while it is its parent
//!   (ADR 0151, step 2).
//! - [`end_now`] ends this process itself, though a thread of it hangs in the system (ADR 0357).
//! - [`running_from`], on macOS, says whether any process runs a program from a directory, as
//!   the system names it now: the updater keeps a bundle in use (ADR 0320). It reads the
//!   process table and signals nothing.
//! - The system's opener starts on an `https` address ([`open_link`], ADR 0127), one kept out
//!   of the log ([`open_link_unlogged`], ADR 0191, 0198), a loopback page ([`open_loopback_link`]),
//!   Brave on macOS ([`open_in_brave`], ADR 0206), a PDF's file ([`open_file_in_viewer`], 0249)
//!   or a listed file or directory once judged ([`judge_external`], [`open_external`], 0319).
//! - A caller can pass one descriptor, which the child finds as its descriptor 3
//!   ([`PassedFd`]): `oso-restart`'s end of the pair for the instance it starts (ADR 0133), or
//!   oso's for its view helper (ADR 0231).
//! - On Unix a child gets only its standard streams and the descriptor passed, whatever else
//!   this process holds, and is started with `posix_spawn`, never a fork, but a terminal's
//!   child on macOS (`unix`, ADR 0137).
//!   Windows starts it through the standard library's `Command` (`other`).
//! - On Windows, [`spawn_sandboxed`] starts the view helper inside its sandbox, an AppContainer
//!   with mitigations in a job object, with two pipes as its standard input and output
//!   (`sandboxed`, ADR 0251).
//!
//! In every build since the terminal ships (ADR 0120).

#[cfg(unix)]
mod account;
mod carried;
mod child;
#[cfg(target_os = "macos")]
mod children;
#[cfg(unix)]
mod end;
mod executable;
mod handles;
mod opener;
#[cfg(unix)]
mod parent;
pub mod pty;
#[cfg(target_os = "macos")]
mod running;
#[cfg(unix)]
mod signal;
mod started;
// Taking `SIGTERM` from its default end, for a session's host (ADR 0312).
#[cfg(unix)]
mod termination;
// A session's host's sandbox from the inside, with its children (ADR 0312).
#[cfg(all(test, target_os = "macos"))]
mod session_host_tests;
#[cfg(unix)]
mod unix;

#[cfg(not(unix))]
mod other;
#[cfg(windows)]
mod sandboxed;
#[cfg(not(unix))]
use other as imp;
#[cfg(unix)]
use unix as imp;

pub use carried::Carried;
pub use child::Child;
#[cfg(unix)]
pub use end::end_now;
pub use executable::Executable;
pub use handles::handles_size_change;
pub use opener::{
    External, judge_external, open_external, open_file_in_viewer, open_in_brave, open_link,
    open_link_unlogged, open_loopback_link,
};
#[cfg(target_os = "macos")]
pub use running::running_from;
#[cfg(windows)]
pub use sandboxed::{Sandboxed, SandboxedSpawn, spawn_sandboxed};
#[cfg(unix)]
pub use termination::{Termination, take_termination};

use std::env;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Starts the log line of every spawn, so that a log can be searched for them.
const SPAWN_MARKER: &str = "oso-process-spawn";

/// The variables every child gets, if set. `PATH` is added separately.
const BASE_ENV: [&str; 12] = [
    "HOME",
    "USER",
    "LOGNAME",
    "TMPDIR",
    "LANG",
    "TERM",
    // Windows cannot start a process without the first of these.
    "SYSTEMROOT",
    "USERPROFILE",
    "TEMP",
    "TMP",
    "PATHEXT",
    "COMSPEC",
];

/// A signal a child is sent: by [`Child::signal_group`] to its group, and `Interrupt` by
/// [`Child::interrupt`] to it alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// Interrupts it (`SIGINT`), as a terminal's `C-c` would: a program may catch it to stop
    /// what it does and go on, or end.
    Interrupt,
    /// Asks it to end (`SIGTERM`), which a program may catch to clean up first.
    Terminate,
    /// Ends it at once (`SIGKILL`).
    Kill,
}

/// Where a child's output stream goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sink {
    /// Goes where this process's goes.
    Inherit,
    /// Readable through the [`Child`].
    Piped,
    /// Thrown away.
    Null,
    /// Goes where the child's standard output goes, into the same pipe, so that the two
    /// streams keep the order they were written in, as Emacs's `shell-command` reads them
    /// (ADR 0261). Only for standard error, and only on Unix: [`spawn`] refuses it elsewhere.
    Stdout,
}

impl From<Sink> for Stdio {
    fn from(sink: Sink) -> Self {
        match sink {
            Sink::Inherit => Self::inherit(),
            Sink::Piped => Self::piped(),
            // `check` refuses it where it reaches here: never in a spawn.
            Sink::Null | Sink::Stdout => Self::null(),
        }
    }
}

/// Where a child's standard input comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Nothing: the child reads the end of its input at once.
    Closed,
    /// Written through the [`Child`]'s `stdin`.
    Piped,
}

impl From<Source> for Stdio {
    fn from(source: Source) -> Self {
        match source {
            Source::Closed => Self::null(),
            Source::Piped => Self::piped(),
        }
    }
}

/// A descriptor a child gets as its descriptor 3 ([`crate::control::INHERITED_FD`]), for as
/// long as the spawn borrows it (ADR 0133). Only Unix has one.
#[derive(Debug, Clone, Copy)]
pub struct PassedFd<'a> {
    #[cfg(unix)]
    fd: std::os::fd::BorrowedFd<'a>,
    #[cfg(not(unix))]
    never: std::convert::Infallible,
    #[cfg(not(unix))]
    life: std::marker::PhantomData<&'a ()>,
}

impl<'a> PassedFd<'a> {
    /// `fd`, to be the child's descriptor 3.
    #[cfg(unix)]
    pub fn new(fd: std::os::fd::BorrowedFd<'a>) -> Self {
        Self { fd }
    }
}

/// A process to start. Its `Debug` shows the names in `set`, never their values.
#[derive(Clone, Copy)]
pub struct Spawn<'a> {
    pub executable: &'a Executable,
    pub args: &'a [OsString],
    /// The directory to run in, this process's if `None`.
    pub cwd: Option<&'a Path>,
    /// The project the child works on. It and everything under it are left out
    /// of the child's `PATH`, but for [`Executable::with_its_directory_first`].
    pub project: Option<&'a Path>,
    /// Variables this program needs on top of the base set, by name. Refused
    /// as `set`'s names are.
    pub inherit: &'a [&'a str],
    /// Its standard input. It must be [`Source::Closed`] for a child in a terminal.
    pub stdin: Source,
    pub stdout: Sink,
    pub stderr: Sink,
    /// Starts it in a process group of its own, so that what a terminal signals to
    /// its foreground group, such as Ctrl-C, does not reach it, and so that
    /// [`Child::signal_group`] reaches what it starts too. It then outlives this
    /// process. Only Unix has this: the dev tooling's caller needs the control socket,
    /// which is not supported elsewhere (ADR 0032, ADR 0055), and git's long runs end
    /// git alone there (ADR 0127).
    pub own_process_group: bool,
    /// Starts it as the leader of a session of its own, with no controlling terminal, so that
    /// nothing it runs can open oso's terminal (`/dev/tty`) to ask for a passphrase or a
    /// password, as `ssh` would: it fails instead (ADR 0127, step 2). It then leads a process
    /// group of its own too, which [`Child::signal_group`] reaches, and outlives this process.
    /// Only Unix has this; elsewhere nothing changes. Not with `terminal` or
    /// `own_process_group`, which it takes the place of.
    pub own_session: bool,
    /// Variables set to these values, after the allowlist and over it. Their
    /// values are not logged. A name that is empty, holds `=` or NUL, or is
    /// `PATH` (this module's own), `LD_*` or `DYLD_*` (the loader's) is refused.
    /// Names and values here and in `inherit` come from oso or the person's own
    /// configuration, never from a project's files, a terminal's output or the
    /// agent channel: a shell runs what some variables name.
    pub set: &'a [(&'a str, &'a OsStr)],
    /// The terminal the child runs in: its standard input, output and error,
    /// and its controlling terminal, in a session of its own. `stdin` must then
    /// be [`Source::Closed`], `stdout` and `stderr` [`Sink::Inherit`], and
    /// `own_process_group` false.
    pub terminal: Option<&'a pty::Slave>,
    /// A descriptor the child gets as its descriptor 3. Not with `terminal`.
    pub pass_fd: Option<PassedFd<'a>>,
    /// Whether the spawn's log line and `Debug` give the arguments' text. False for a child
    /// whose arguments carry what came from outside oso or what a person wrote, such as a
    /// hosted agent session's name taken from a transcript, its brief or its instructions
    /// (ADR 0145): then they give only how many there are.
    pub args_logged: bool,
}

/// A spawn's arguments as its log line and `Debug` give them: their text, or with
/// [`Spawn::args_logged`] false, only their count.
struct LoggedArgs<'a>(&'a Spawn<'a>);

impl fmt::Debug for LoggedArgs<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.args_logged {
            fmt::Debug::fmt(self.0.args, f)
        } else {
            write!(f, "[{} arguments not logged]", self.0.args.len())
        }
    }
}

impl fmt::Debug for Spawn<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spawn")
            .field("executable", self.executable)
            .field("args", &LoggedArgs(self))
            .field("cwd", &self.cwd)
            .field("project", &self.project)
            .field("inherit", &self.inherit)
            .field("stdin", &self.stdin)
            .field("stdout", &self.stdout)
            .field("stderr", &self.stderr)
            .field("own_process_group", &self.own_process_group)
            .field("own_session", &self.own_session)
            .field(
                "set",
                &self.set.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            )
            .field("terminal", &self.terminal)
            .field("pass_fd", &self.pass_fd)
            .field("args_logged", &self.args_logged)
            .finish()
    }
}

/// The `PATH` of a child that finds no program: a directory that is empty, or is not there, as on some Linux. It is under
/// `/var`, which is root's, so nobody else can make it or put a program in it.
const NO_PROGRAMS: &str = "/var/empty";

/// Starts a process. It reads the file system to build the child's `PATH`, so it never runs on
/// the UI thread.
pub fn spawn(request: &Spawn<'_>) -> io::Result<Child> {
    spawn_with(request, true)
}

/// As [`spawn`], but the child finds no program by its name: its `PATH` is one fixed directory that holds none. For one
/// that would start a program oso does not want started (ADR 0387).
///
/// The promise is for macOS and Linux, and for names looked up on `PATH`. A child may still start a program by its whole
/// path, or look in directories it knows itself.
///
/// # Errors
///
/// As [`spawn`]; and always on Windows, where nothing is started: a program there is also found in the current directory
/// and in the system's own ones, whatever `PATH` says.
pub fn spawn_finding_no_programs(request: &Spawn<'_>) -> io::Result<Child> {
    if cfg!(not(unix)) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a child that finds no programs is not to be had on this system",
        ));
    }
    spawn_with(request, false)
}

fn spawn_with(request: &Spawn<'_>, finds_programs: bool) -> io::Result<Child> {
    check(request)?;
    let first = (request.executable.first_directory()).filter(|_| finds_programs);
    let path = if finds_programs {
        path_of_child(first, request.project)?
    } else {
        NO_PROGRAMS.into()
    };
    let variables = allowed_env(env::vars_os(), request.inherit);
    log::info!(
        "{SPAWN_MARKER}: {} {:?} in {:?}{}{}{} with PATH{} and {:?}",
        request.executable.path().display(),
        LoggedArgs(request),
        request.cwd,
        if request.terminal.is_some() {
            " in a terminal"
        } else {
            ""
        },
        if request.stdin == Source::Piped {
            " with standard input piped"
        } else {
            ""
        },
        if request.pass_fd.is_some() {
            " with a descriptor passed"
        } else {
            ""
        },
        if !finds_programs {
            " of no programs"
        } else if first.is_some() {
            ", its own directory first,"
        } else {
            ""
        },
        variables
            .iter()
            .map(|(name, _)| name.as_os_str())
            .chain(request.set.iter().map(|(name, _)| OsStr::new(name)))
            .collect::<Vec<_>>(),
    );
    let mut environment = variables;
    environment.push(("PATH".into(), path));
    environment.extend(
        request
            .set
            .iter()
            .map(|&(name, value)| (OsString::from(name), value.to_owned())),
    );
    imp::start(request, &environment)
}

/// The `PATH` that [`spawn`] gives a child, for `project`, with the directory `first` before it: for a program that
/// another one starts for oso. It reads the file system, so it never runs on the UI thread.
///
/// # Errors
///
/// If a directory's name cannot stand in a `PATH`.
pub fn path_from(first: &Path, project: Option<&Path>) -> io::Result<OsString> {
    path_of_child(Some(first), project)
}

fn path_of_child(first: Option<&Path>, project: Option<&Path>) -> io::Result<OsString> {
    let current = env::current_dir().ok();
    let path = env::var_os("PATH").unwrap_or_default();
    let mut dirs = search_dirs(&path, current.as_deref(), project);
    if let Some(first) = first {
        dirs.insert(0, first.to_owned());
    }
    env::join_paths(dirs).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
}

/// Refuses what [`Spawn`] says it refuses.
fn check(request: &Spawn<'_>) -> io::Result<()> {
    let invalid = |message: String| Err(io::Error::new(io::ErrorKind::InvalidInput, message));
    if request.terminal.is_some()
        && (request.stdin != Source::Closed
            || request.stdout != Sink::Inherit
            || request.stderr != Sink::Inherit
            || request.own_process_group
            || request.own_session)
    {
        return invalid(
            "a child in a terminal has the terminal as its streams and its own session".into(),
        );
    }
    if request.stdout == Sink::Stdout {
        return invalid("standard output cannot go where standard output goes".into());
    }
    if request.stderr == Sink::Stdout && (cfg!(not(unix)) || request.terminal.is_some()) {
        return invalid(
            "standard error joins standard output only on Unix, outside a terminal".into(),
        );
    }
    if request.own_session && request.own_process_group {
        return invalid("a child in a session of its own leads its own group already".into());
    }
    if request.terminal.is_some() && request.pass_fd.is_some() {
        return invalid("a child in a terminal gets no other descriptor".into());
    }
    let names = request
        .set
        .iter()
        .map(|(name, _)| name)
        .chain(request.inherit);
    match names.into_iter().find(|name| !may_pass(name)) {
        Some(name) => invalid(format!("{name:?} may not be passed to a child")),
        None => Ok(()),
    }
}

/// Whether a caller may pass the variable `name` to a child, by value or by name: not empty,
/// with no `=` or NUL, and neither `PATH`, which this module sets itself, nor the loader's
/// `LD_*` and `DYLD_*` (ADR 0047). [`Spawn`] refuses any other.
pub fn may_pass(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    let name = if cfg!(windows) { upper.as_str() } else { name };
    !name.is_empty()
        && !name.contains(['=', '\0'])
        && name != "PATH"
        && !name.starts_with("LD_")
        && !name.starts_with("DYLD_")
}

/// The shell the user database gives the account oso runs as, if it is an
/// absolute path. `None` where there is no user database. It may wait on a
/// directory service, so it never runs on the UI thread.
pub fn account_shell() -> Option<PathBuf> {
    #[cfg(unix)]
    {
        account::shell()
    }
    #[cfg(not(unix))]
    {
        None
    }
}

/// When the process `pid` started, or `None` if there is no such process. A process ID is
/// reused once its process has ended and been reaped, so a caller that recorded when a process
/// started tells it from a later one by this (ADR 0121). On Linux it can be a second off, as
/// the boot time it counts from is whole seconds.
///
/// # Errors
///
/// When the system does not say: the process may run, but its start cannot be told, as when
/// another user's process is not ours to read, or on a system this does not support.
pub fn start_time(pid: u32) -> std::io::Result<Option<std::time::SystemTime>> {
    started::of(pid)
}

/// When the process `pid` started, as [`start_time`], and the number of its process group, read
/// together. A group's number stays taken while a process is in it, also once its leader has gone,
/// so a caller that started the leader in a group of its own knows what that started (ADR 0360).
///
/// # Errors
///
/// As [`start_time`].
pub fn start_and_group(pid: u32) -> io::Result<Option<(std::time::SystemTime, u32)>> {
    started::with_group(pid)
}

/// Asks this process's parent to end with `SIGTERM`, if `parent` is its parent now: `oso mcp`
/// stops the Claude Code session that started it once that session moved into oso (ADR 0151).
/// It signals no other process, never sends `SIGKILL`, and never the first process.
///
/// # Errors
///
/// `NotFound` if `parent` is not this process's parent; `Unsupported` where there are no
/// signals, as on Windows; or why the system did not send it.
pub fn terminate_parent(parent: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        parent::terminate(parent)
    }
    #[cfg(not(unix))]
    {
        let _ = parent;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this system has no signal to ask a process to end",
        ))
    }
}

/// The directories of `path`, a `PATH` value, that may supply a program: only
/// absolute ones that exist, and neither `current` nor `project` or anything
/// under it. One that does not exist cannot be told apart from the project, and
/// could appear later.
fn search_dirs(path: &OsStr, current: Option<&Path>, project: Option<&Path>) -> Vec<PathBuf> {
    let real = |dir: &Path| fs::canonicalize(dir).unwrap_or_else(|_| dir.to_owned());
    let current = current.map(real);
    let project = project.map(real);
    env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .filter(|dir| {
            fs::canonicalize(dir).is_ok_and(|dir| {
                current.as_deref() != Some(&*dir)
                    && project
                        .as_deref()
                        .is_none_or(|project| !dir.starts_with(project))
            })
        })
        .collect()
}

/// The variables of `variables` that a child may see: the base set, `LC_*`
/// and the names in `inherit`.
fn allowed_env(
    variables: impl Iterator<Item = (OsString, OsString)>,
    inherit: &[&str],
) -> Vec<(OsString, OsString)> {
    variables
        .filter(|(name, _)| {
            let name = name.to_string_lossy();
            name.starts_with("LC_")
                || BASE_ENV.iter().chain(inherit).any(|allowed| {
                    if cfg!(windows) {
                        name.eq_ignore_ascii_case(allowed)
                    } else {
                        name == *allowed
                    }
                })
        })
        .collect()
}

/// The program called `name` in `dir`.
fn find_in(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = dir.join(name);
    if is_executable(&path) {
        return Some(path);
    }
    let path = dir.join(format!("{name}.exe"));
    (cfg!(windows) && is_executable(&path)).then_some(path)
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

/// The standard library's `Command` for `request`, with exactly the variables of `environment`,
/// the last of a name winning: where oso does not start a child by hand, Windows, and a
/// terminal's child on macOS (ADR 0137).
#[cfg(any(not(unix), target_os = "macos"))]
fn command(request: &Spawn<'_>, environment: &[(OsString, OsString)]) -> std::process::Command {
    #[expect(
        clippy::disallowed_methods,
        reason = "this module is the one place allowed to spawn (ADR 0010)"
    )]
    let mut command = std::process::Command::new(request.executable.path());
    command
        .args(request.args)
        .env_clear()
        .envs(environment.iter().map(|(name, value)| (name, value)));
    if let Some(cwd) = request.cwd {
        command.current_dir(cwd);
    }
    command
}

#[cfg(test)]
mod tests {
    use super::{Executable, allowed_env, search_dirs};
    use std::env;
    use std::ffi::OsString;
    use std::fs;
    use std::io;
    use std::path::{Path, PathBuf};

    /// A shell function: whether the shell holds the descriptor `$1`. On macOS a `stat` of
    /// `/dev/fd/N` can fail with `EBADF` for an open N while other processes look up `/dev/fd`,
    /// so a "no" is checked with a `dup`, which does not go through `/dev/fd`: to two numbers,
    /// as a copy of a number to itself proves nothing.
    #[cfg(unix)]
    pub(super) const HOLDS: &str = "holds() { test -e /dev/fd/$1 || \
         ([ $1 -lt 3 ] || exec 2>/dev/null; exec 8<&$1 9<&$1); }";

    /// A fresh directory for one test, with no links in its path.
    fn scratch_dir(name: &str) -> PathBuf {
        let name = format!("oso-process-test-{}-{name}", std::process::id());
        let path = fs::canonicalize(env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        path
    }

    fn path_of(dirs: &[&Path]) -> OsString {
        env::join_paths(dirs).unwrap()
    }

    /// The process group of a long `sleep`, started with or without its own.
    #[cfg(unix)]
    fn group_of_a_child(own_process_group: bool) -> (u32, u32) {
        use super::{Sink, Source, Spawn, spawn};
        use std::io::Read;
        let start = |name: &str, args: &[OsString], stdout: Sink| {
            spawn(&Spawn {
                executable: &Executable::from_path(name, None).unwrap(),
                args,
                cwd: None,
                project: None,
                inherit: &[],
                stdin: Source::Closed,
                stdout,
                stderr: Sink::Null,
                own_process_group: name == "sleep" && own_process_group,
                own_session: false,
                set: &[],
                terminal: None,
                pass_fd: None,
                args_logged: true,
            })
            .unwrap()
        };
        let mut child = start("sleep", &["60".into()], Sink::Null);
        let args = [
            "-o".into(),
            "pgid=".into(),
            "-p".into(),
            child.id().to_string().into(),
        ];
        let mut ps = start("ps", &args, Sink::Piped);
        let mut output = String::new();
        ps.stdout
            .take()
            .unwrap()
            .read_to_string(&mut output)
            .unwrap();
        ps.wait().unwrap();
        let pid = child.id();
        child.kill().unwrap();
        child.wait().unwrap();
        (pid, output.trim().parse().unwrap())
    }

    #[cfg(unix)]
    #[test]
    fn a_child_has_its_own_process_group_only_if_asked() {
        let (pid, group) = group_of_a_child(true);
        assert_eq!(group, pid, "it leads a group of its own");
        let (pid, group) = group_of_a_child(false);
        assert_ne!(group, pid, "it stays in this process's group");
    }

    #[cfg(unix)]
    #[test]
    fn a_child_in_a_session_of_its_own_has_no_terminal_and_leads_its_group() {
        use super::{Sink, Source, Spawn, spawn};
        // `ps` marks a session's leader with `s` in its state, on macOS and Linux alike.
        let script = "if (exec 3</dev/tty) 2>/dev/null; then echo tty; else echo none; fi; \
                      echo $$; ps -o pgid= -p $$; ps -o stat= -p $$";
        let child = spawn(&Spawn {
            executable: &Executable::from_path("sh", None).unwrap(),
            args: &["-c".into(), script.into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: true,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let out = child.wait_with_output().unwrap();
        let out = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<&str> = out.lines().map(str::trim).collect();
        assert_eq!(
            lines.first(),
            Some(&"none"),
            "it cannot open a terminal: {out}"
        );
        assert_eq!(lines.get(1), lines.get(2), "it leads its group: {out}");
        assert!(
            lines.get(3).is_some_and(|stat| stat.contains('s')),
            "it leads a session: {out}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_session_of_its_own_is_refused_with_a_group_or_a_terminal_asked_too() {
        use super::{Sink, Source, Spawn, spawn};
        let refused = spawn(&Spawn {
            executable: &Executable::from_path("sh", None).unwrap(),
            args: &[],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: true,
            own_session: true,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        });
        assert!(refused.is_err_and(|e| e.kind() == std::io::ErrorKind::InvalidInput));
    }

    /// `sh -c script`, piped out, in a process group of its own if `group`.
    #[cfg(unix)]
    fn shell(script: &str, group: bool) -> super::Child {
        use super::{Sink, Source, Spawn, spawn};
        spawn(&Spawn {
            executable: &Executable::from_path("sh", None).unwrap(),
            args: &["-c".into(), script.into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: group,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap()
    }

    /// Whether a process `pid` is listed, as `ps` says.
    #[cfg(unix)]
    fn listed(pid: &str) -> bool {
        use super::{Sink, Source, Spawn, spawn};
        let ps = spawn(&Spawn {
            executable: &Executable::from_path("ps", None).unwrap(),
            args: &["-o".into(), "stat=".into(), "-p".into(), pid.into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let out = ps.wait_with_output().unwrap();
        // A zombie waits for its new parent to reap it, and runs nothing.
        let stat = String::from_utf8_lossy(&out.stdout);
        !stat.trim().is_empty() && !stat.trim().starts_with('Z')
    }

    #[cfg(unix)]
    #[test]
    fn terminate_asks_the_child_alone_to_end() {
        use std::os::unix::process::ExitStatusExt;
        let mut child = shell("exec sleep 60", false);
        child.terminate().unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(15), "{status:?}");
        // Once waited for, nothing more is sent.
        child.terminate().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn interrupt_reaches_the_child_alone_not_what_it_started() {
        use super::Signal;
        use std::io::{BufRead, BufReader};
        use std::os::unix::process::ExitStatusExt;
        let mut child = shell("exec sleep 60", false);
        child.interrupt().unwrap();
        let status = child.wait().unwrap();
        assert_eq!(status.signal(), Some(2), "{status:?}");
        // Once waited for, nothing more is sent.
        child.interrupt().unwrap();

        let mut child = shell("sleep 60 & echo $!; wait", true);
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let grandchild = line.trim().to_owned();
        child.interrupt().unwrap();
        let ended = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            child.exited().unwrap()
        });
        assert!(ended, "the child did not end");
        assert!(listed(&grandchild), "the grandchild was signalled too");
        // Unreaped, the child's group is still its own to end.
        let _ = child.signal_group(Signal::Kill);
        child.wait().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_group_signal_reaches_what_the_child_started() {
        use super::Signal;
        use std::io::{BufRead, BufReader};
        let mut child = shell("sleep 60 & echo $!; wait", true);
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let grandchild = line.trim().to_owned();
        assert!(listed(&grandchild));
        child.signal_group(Signal::Terminate).unwrap();
        child.wait().unwrap();
        let gone = (0..200).any(|_| {
            std::thread::sleep(std::time::Duration::from_millis(10));
            !listed(&grandchild)
        });
        assert!(gone, "the grandchild {grandchild} still runs");
        child.signal_group(Signal::Kill).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_group_signal_is_refused_for_a_child_in_this_group() {
        use super::Signal;
        let mut child = shell("exec sleep 60", false);
        let error = child.signal_group(Signal::Kill).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn only_absolute_paths_are_accepted_as_absolute() {
        for relative in ["cargo", "./cargo", "bin/cargo", ""] {
            let error = Executable::absolute(relative).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{relative:?}");
        }
        let directory = scratch_dir("absolute");
        let error = Executable::absolute(&directory).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound, "a directory");
        let error = Executable::absolute(directory.join("nothing")).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn the_loader_and_path_variables_may_not_be_passed() {
        use super::may_pass;
        for name in [
            "",
            "A=B",
            "A\0B",
            "PATH",
            "LD_PRELOAD",
            "DYLD_INSERT_LIBRARIES",
        ] {
            assert!(!may_pass(name), "{name:?}");
        }
        for name in ["TERM", "OSO_TERMINAL_TOKEN", "SSH_AUTH_SOCK"] {
            assert!(may_pass(name), "{name:?}");
        }
        // Windows reads names in any case; the loaders and shells of Unix do not.
        for name in ["Path", "ld_preload"] {
            assert_eq!(may_pass(name), !cfg!(windows), "{name:?}");
        }
    }

    #[test]
    fn a_program_name_is_not_a_path() {
        for name in ["./cargo", "bin/cargo", "../cargo", ".", ".."] {
            let error = Executable::from_path(name, None).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
        }
    }

    #[test]
    fn the_search_leaves_out_relative_entries_the_current_directory_and_the_project() {
        let root = scratch_dir("search");
        let (current, project, nested, tools) = (
            root.join("current"),
            root.join("project"),
            root.join("project").join("bin"),
            root.join("tools"),
        );
        for dir in [&current, &project, &nested, &tools] {
            fs::create_dir_all(dir).unwrap();
        }
        let path = path_of(&[
            Path::new("relative"),
            Path::new("."),
            &current,
            &project,
            &nested,
            &tools,
        ]);
        assert_eq!(
            search_dirs(&path, Some(&current), Some(&project)),
            std::slice::from_ref(&tools)
        );
        // The same directory, reached another way.
        let around = path_of(&[&project.join("..").join("project"), &tools]);
        assert_eq!(
            search_dirs(&around, None, Some(&project)),
            std::slice::from_ref(&tools)
        );
        // What does not exist yet may never be searched.
        let missing = path_of(&[&root.join("missing"), &tools]);
        assert_eq!(
            search_dirs(&missing, None, None),
            std::slice::from_ref(&tools)
        );
        // An empty entry means the current directory to a shell.
        let empty = env::join_paths([Path::new(""), &tools]).unwrap();
        assert_eq!(search_dirs(&empty, None, None), [tools]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_environment_is_an_allowlist() {
        let variables = [
            ("HOME", "/h"),
            ("LC_ALL", "C"),
            ("RUST_LOG", "debug"),
            ("LD_PRELOAD", "/evil.so"),
            ("DYLD_INSERT_LIBRARIES", "/evil.dylib"),
            ("AWS_SECRET_ACCESS_KEY", "s3cret"),
            ("PATH", "/ignored"),
            ("home", "/lower"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value)));
        let names = |inherit: &[&str]| -> Vec<String> {
            allowed_env(variables.clone().into_iter(), inherit)
                .into_iter()
                .map(|(name, _)| name.into_string().unwrap())
                .collect()
        };
        let lower = cfg!(windows).then(|| "home".to_owned());
        let expected = |extra: &[&str]| -> Vec<String> {
            ["HOME", "LC_ALL"]
                .iter()
                .chain(extra)
                .map(ToString::to_string)
                .chain(lower.clone())
                .collect()
        };
        assert_eq!(names(&[]), expected(&[]));
        assert_eq!(names(&["RUST_LOG"]), expected(&["RUST_LOG"]));
    }

    #[cfg(unix)]
    #[test]
    fn a_child_runs_where_it_is_told_with_only_the_allowed_variables() {
        use super::{Sink, Source, Spawn, spawn};
        use std::io::Read;

        let program = Executable::from_path("sh", None).unwrap();
        let args = [OsString::from("-c"), OsString::from("pwd; env; cat")];
        let cwd = scratch_dir("child");
        let mut child = spawn(&Spawn {
            executable: &program,
            args: &args,
            cwd: Some(&cwd),
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let mut output = String::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut output)
            .unwrap();
        assert!(child.wait().unwrap().success(), "cat sees a closed stdin");
        let mut lines = output.lines();
        assert_eq!(Path::new(lines.next().unwrap()), cwd);
        for line in lines {
            let name = line.split('=').next().unwrap();
            // The shell adds a few variables of its own.
            let known = [
                "PATH",
                "PWD",
                "OLDPWD",
                "SHLVL",
                "_",
                "__CF_USER_TEXT_ENCODING",
            ];
            assert!(
                known.contains(&name) || name.starts_with("LC_") || super::BASE_ENV.contains(&name),
                "{line}"
            );
        }
        fs::remove_dir_all(cwd).unwrap();
    }

    /// A child finds `env` by its name, and none does that is started to find no programs. A caller's `PATH` is refused by
    /// both.
    #[cfg(unix)]
    #[test]
    fn a_child_that_finds_no_programs_runs_none_by_its_name() {
        use super::{Child, NO_PROGRAMS, Sink, Source, Spawn, spawn, spawn_finding_no_programs};
        use std::ffi::OsStr;
        use std::io::{self, Read};

        type Start = fn(&Spawn<'_>) -> io::Result<Child>;
        let shell = Executable::absolute("/bin/sh").unwrap();
        // `env` is no command of the shell's own. By its whole path it runs in both.
        let args = ["-c", "env >/dev/null && echo found; /usr/bin/env"].map(OsString::from);
        let run = |start: Start, set: &[(&str, &OsStr)]| -> io::Result<String> {
            let mut child = start(&Spawn {
                executable: &shell,
                args: &args,
                cwd: None,
                project: None,
                inherit: &[],
                stdin: Source::Closed,
                stdout: Sink::Piped,
                stderr: Sink::Null,
                own_process_group: false,
                own_session: false,
                set,
                terminal: None,
                pass_fd: None,
                args_logged: true,
            })?;
            let mut said = String::new();
            child.stdout.take().unwrap().read_to_string(&mut said)?;
            child.wait()?;
            Ok(said)
        };
        assert!(run(spawn, &[]).unwrap().starts_with("found\n"));
        let said = run(spawn_finding_no_programs, &[("A", OsStr::new("1"))]).unwrap();
        assert!(!said.contains("found"), "{said}");
        let paths: Vec<_> = (said.lines())
            .filter(|line| line.starts_with("PATH=") || line.starts_with("A="))
            .collect();
        assert_eq!(paths.len(), 2, "{said}");
        assert!(paths.contains(&format!("PATH={NO_PROGRAMS}").as_str()) && paths.contains(&"A=1"));
        for start in [spawn as Start, spawn_finding_no_programs] {
            for path in ["/bin", NO_PROGRAMS, ""] {
                let refused = run(start, &[("PATH", OsStr::new(path))]).unwrap_err();
                assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
            }
        }
    }

    /// The `PATH` that `program`, which prints it, is started with for `project`.
    #[cfg(unix)]
    fn path_given_to(program: &Executable, project: &Path) -> Vec<PathBuf> {
        use super::{Sink, Source, Spawn, spawn};
        let child = spawn(&Spawn {
            executable: program,
            args: &[],
            cwd: Some(project),
            project: Some(project),
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let out = child.wait_with_output().unwrap();
        env::split_paths(String::from_utf8(out.stdout).unwrap().trim()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn only_a_program_that_asks_has_its_own_directory_first_in_its_path() {
        use std::os::unix::fs::PermissionsExt;
        let project = scratch_dir("first");
        let bin = project.join("_opam").join("bin");
        fs::create_dir_all(&bin).unwrap();
        let file = bin.join("server");
        fs::write(&file, "#!/bin/sh\necho \"$PATH\"\n").unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        let program = Executable::absolute(&file).unwrap();
        let plain = path_given_to(&program, &project);
        assert!(!plain.is_empty(), "the rest of PATH");
        assert!(
            !plain.iter().any(|dir| dir.starts_with(&project)),
            "{plain:?}"
        );

        let first = path_given_to(&program.with_its_directory_first(), &project);
        assert_eq!(first[0], bin);
        assert_eq!(first[1..], plain, "all else as before");
        fs::remove_dir_all(project).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_piped_standard_input_reaches_the_child() {
        use super::{Sink, Source, Spawn, spawn};
        use std::io::{Read, Write};

        let program = Executable::from_path("cat", None).unwrap();
        let mut child = spawn(&Spawn {
            executable: &program,
            args: &[],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(b"one\ntwo\n").unwrap();
        drop(input);
        let mut output = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .read_to_end(&mut output)
            .unwrap();
        assert!(child.wait().unwrap().success());
        assert_eq!(output, b"one\ntwo\n");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_run_is_not_an_executable() {
        let directory = scratch_dir("mode");
        let file = directory.join("not-a-program");
        fs::write(&file, b"x").unwrap();
        assert_eq!(
            Executable::absolute(&file).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn no_spawn_forks_but_a_terminals_on_macos() {
        use super::{PassedFd, Sink, Source, Spawn, pty, spawn};
        use std::os::fd::AsFd;
        use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

        // Forks on this test's thread from here on: the prepare handler `pthread_atfork`
        // stores runs on the forking thread before every `fork`, and `posix_spawn` runs none.
        // Statics, as the handler takes no argument; they live only in this test.
        static WATCHED: AtomicUsize = AtomicUsize::new(0);
        static FORKS: AtomicU32 = AtomicU32::new(0);
        extern "C" fn counted() {
            // SAFETY: `pthread_self` takes nothing and cannot fail.
            if unsafe { libc::pthread_self() } as usize == WATCHED.load(Ordering::SeqCst) {
                FORKS.fetch_add(1, Ordering::SeqCst);
            }
        }
        // SAFETY: `pthread_self` takes nothing and cannot fail.
        WATCHED.store(unsafe { libc::pthread_self() } as usize, Ordering::SeqCst);
        // SAFETY: `pthread_atfork` stores the handler, a function that lives as long as the
        // process and only reads and adds to atomics.
        let registered = unsafe { libc::pthread_atfork(Some(counted), None, None) };
        assert_eq!(registered, 0);
        let forks = |request: Spawn<'_>| {
            let before = FORKS.load(Ordering::SeqCst);
            assert!(spawn(&request).unwrap().wait().unwrap().success());
            FORKS.load(Ordering::SeqCst) - before
        };
        let sh = Executable::absolute("/bin/sh").unwrap();
        let args = ["-c".into(), "true".into()];
        let plain = Spawn {
            executable: &sh,
            args: &args,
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
            pass_fd: None,
            args_logged: true,
        };
        let (_reader, writer) = std::io::pipe().unwrap();
        let size = pty::Size {
            rows: 24,
            columns: 80,
            width: 0,
            height: 0,
        };
        let (_master, slave) = pty::open(size).unwrap();
        let piped = Spawn {
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Piped,
            ..plain
        };
        let grouped = Spawn {
            own_process_group: true,
            own_session: false,
            ..plain
        };
        let passed = Spawn {
            pass_fd: Some(PassedFd::new(writer.as_fd())),
            args_logged: true,
            ..plain
        };
        let in_terminal = Spawn {
            stdout: Sink::Inherit,
            stderr: Sink::Inherit,
            terminal: Some(&slave),
            ..plain
        };
        for (name, request) in [
            ("plain", plain),
            ("piped", piped),
            ("in a group of its own", grouped),
            ("with a descriptor passed", passed),
        ] {
            assert_eq!(forks(request), 0, "{name}");
        }
        // Only a child's own `TIOCSCTTY` gives macOS a controlling terminal (ADR 0137).
        let expected = u32::from(cfg!(target_os = "macos"));
        assert_eq!(forks(in_terminal), expected, "in a terminal");
    }

    #[cfg(unix)]
    #[test]
    fn a_spawn_whose_arguments_are_not_logged_gives_only_their_count() {
        use super::{LoggedArgs, Sink, Source, Spawn};
        let sh = Executable::absolute("/bin/sh").unwrap();
        let args = ["--name=Fix the login".into(), "a brief".into()];
        let quiet = Spawn {
            executable: &sh,
            args: &args,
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
            pass_fd: None,
            args_logged: false,
        };
        let shown = format!("{quiet:?} {:?}", LoggedArgs(&quiet));
        assert!(
            !shown.contains("Fix the login") && !shown.contains("brief"),
            "{shown}"
        );
        assert!(shown.contains("[2 arguments not logged]"), "{shown}");
        let loud = Spawn {
            args_logged: true,
            ..quiet
        };
        assert!(format!("{:?}", LoggedArgs(&loud)).contains("Fix the login"));
    }
}
