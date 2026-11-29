//! Finding and running `je` (ADR 0191): `[jejeje] je` by absolute path, else `je` on `PATH`
//! without the current directory and the project, through `oso-platform::process`. oso never
//! downloads, installs or updates it.
//!
//! Must not depend on: the editor or the UI thread; this runs on jejeje's thread.
//!
//! - A run gets the base variables and `NO_COLOR=1`, its input closed, the home directory as
//!   its own, a session of its own so nothing it runs can open oso's terminal, and is killed
//!   past its limit.
//! - What it writes is read within [`MAX_OUTPUT`] and shown, never run: its controls, invisible
//!   and bidi characters as `\u{…}` escapes ([`crate::git::printable`]). Its arguments are
//!   oso's own, so the spawn's log line gives them; its output reaches no log.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

use crate::git::{GitError, collect, printable, read_at_most};

/// The most bytes of a run's output read.
pub(super) const MAX_OUTPUT: usize = 1024 * 1024;
/// The most characters of a line shown in the echo area.
const MAX_SHOWN: usize = 200;
/// The most characters of what `je` wrote to standard error said with a failure.
const MAX_ERROR: usize = 300;

/// The `je` to run: `configured`, an absolute path, else `je` on `PATH`, leaving out the
/// current directory, `project` and what is under it.
pub(super) fn find(
    configured: Option<&Path>,
    project: Option<&Path>,
) -> Result<Executable, String> {
    find_named("je", configured, project)
}

/// [`find`] of a program called `name`, for a test.
pub(super) fn find_named(
    name: &str,
    configured: Option<&Path>,
    project: Option<&Path>,
) -> Result<Executable, String> {
    let found = match configured {
        Some(path) => Executable::absolute(path),
        None => Executable::from_path(name, project),
    }
    .map_err(|e| e.to_string())?;
    // A `.bat` or `.cmd` runs through `cmd.exe`, whose quoting has let arguments run commands
    // (CVE-2024-24576).
    let exe = (found.path().extension()).is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    if cfg!(windows) && !exe {
        return Err(format!(
            "{} is not an .exe: oso starts no .bat or .cmd as je",
            found.path().display()
        ));
    }
    Ok(found)
}

/// Runs `je` with `args`, oso's own, leaving `project` out of its `PATH`, and gives what it
/// wrote to standard output, as UTF-8 with any bad byte replaced. Refused: a run past `limit`,
/// one that fails, and one that writes more than [`MAX_OUTPUT`].
pub(super) fn run(
    je: &Executable,
    args: &[&str],
    project: Option<&Path>,
    limit: Duration,
) -> Result<String, String> {
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let home = oso_platform::privacy::home().filter(|home| home.is_absolute());
    // Not oso's own directory, which may be a project's: `je` is asked nothing of one.
    let child = start(je, &args, home.as_deref(), project, true)
        .map_err(|e| format!("cannot run je: {e}"))?;
    let read = |stdout| read_at_most(stdout, MAX_OUTPUT);
    let out = collect(child, None, read, limit).map_err(|e| match e {
        GitError::TimedOut => format!(
            "je took more than {} s and was stopped",
            limit.as_secs_f64()
        ),
        other => format!("cannot run je: {other}"),
    })?;
    if out.cut {
        return Err(format!("je wrote more than {} MiB", MAX_OUTPUT >> 20));
    }
    if !out.status.success() {
        let said = printable(out.stderr.trim(), MAX_ERROR);
        let status = (out.status.code()).map_or_else(
            || out.status.to_string(),
            |code| format!("exit status {code}"),
        );
        return Err(format!("je failed ({status}): {said}"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Starts `program` with `args` in `cwd`, leaving `project` out of its `PATH`: the base
/// variables, `NO_COLOR=1` and `GOTOOLCHAIN=local`, so that a project's `go.mod` fetches no
/// other Go, its input closed, its output and errors piped, in a session of its own, so that it
/// leads a process group that [`super::stream`] ends whole. `logged` says whether the spawn's
/// log line may give the arguments: only when they are all oso's own, never a command the person
/// wrote.
pub(super) fn start(
    program: &Executable,
    args: &[OsString],
    cwd: Option<&Path>,
    project: Option<&Path>,
    logged: bool,
) -> std::io::Result<oso_platform::process::Child> {
    spawn(&Spawn {
        executable: program,
        args,
        cwd,
        project,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: true,
        set: &[
            ("NO_COLOR", OsStr::new("1")),
            ("GOTOOLCHAIN", OsStr::new("local")),
        ],
        terminal: None,
        pass_fd: None,
        args_logged: logged,
    })
}

/// The first line of `text` with words, trimmed, as a person is shown it.
pub(super) fn first_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    printable(line.unwrap_or_default(), MAX_SHOWN)
}

/// The directory `je config template_dir` said: its value after `=`, or the whole line, with
/// `~/` taken as `home`. It must be an absolute path of characters a person can read.
pub(super) fn template_dir(said: &str, home: Option<&Path>) -> Result<PathBuf, String> {
    let line = said.lines().map(str::trim).find(|line| !line.is_empty());
    let value = line
        .map(|line| line.split_once('=').map_or(line, |(_, value)| value.trim()))
        .unwrap_or_default();
    if value.is_empty() {
        return Err("template_dir is not set: je config template_dir PATH sets it".to_owned());
    }
    if printable(value, usize::MAX) != value {
        return Err(format!(
            "je's template_dir holds a character oso does not open: {}",
            printable(value, MAX_SHOWN)
        ));
    }
    let path = match value.strip_prefix("~/") {
        Some(rest) => home.map(|home| home.join(rest)),
        None => Some(PathBuf::from(value)),
    };
    path.filter(|path| path.is_absolute()).ok_or_else(|| {
        format!(
            "je's template_dir is not an absolute path: {}",
            printable(value, MAX_SHOWN)
        )
    })
}

#[cfg(test)]
#[path = "je_tests.rs"]
mod tests;
