//! What shows a Rust program's values in LLDB (ADR 0371): the formatters that come with the project's
//! toolchain, found by asking its `rustc` where it is, and oso's own for enums, lists and
//! strings (`oso_rust_enums.py`), which takes the place of theirs.
//!
//! Must not depend on: the editor's state or the UI thread. It runs `rustc` and reads and writes the disk,
//! so its callers run it on a thread.
//!
//! - `rustc` is asked only for a trusted project, with no shell, a time limit and a bound on what it says.
//! - LLDB runs the formatters, which are Python. None is taken from the project.
//! - A program is debugged without them as well: a failure is a line for the person, and no more.

use std::ffi::OsStr;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_dap::ask::Launch;
use oso_platform::privacy::PrivateDir;
use oso_platform::process::{self, Sink, Source, Spawn};

use crate::app::shell_command::run::trusted_program;
use crate::git::{Long, Next, TrustedRoot};
use crate::sessions::driver::opencode::kept::{is_right, replace};

/// oso's formatter for enums, lists and strings.
const ENUMS: &str = include_str!("rust/oso_rust_enums.py");
/// Its file's name, which is the module's name in LLDB.
const ENUMS_FILE: &str = "oso_rust_enums.py";
/// The toolchain's files that are read, in [`ETC`]. The second is read by the first.
const FILES: [&str; 3] = ["lldb_lookup.py", "lldb_providers.py", "lldb_commands"];
/// Where they are in a toolchain.
const ETC: &str = "lib/rustlib/etc";
/// How long `rustc` has to say where its toolchain is, and how often it is looked at.
const LIMIT: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(20);
/// The most bytes read of its answer, a path.
const MAX_SAID: usize = 4096;
/// The variables that choose the toolchain. `rustc` gets those of them that cargo gets in a build.
const CHOOSE: [&str; 3] = ["CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN"];
/// Has `rustup` say that a toolchain is not there, and not download it.
const NO_DOWNLOAD: (&str, &str) = ("RUSTUP_AUTO_INSTALL", "0");

/// The formatters for a program: the directory of the toolchain's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Formatters {
    pub(super) etc: PathBuf,
}

/// The directory that says which toolchain made a program of the project at `root`: `runs_in` for one that
/// cargo built there, else the nearest to `program` with a `Cargo.toml`. `None` if it is no Rust program, as
/// far as that tells. It looks at the disk.
pub(super) fn place(root: &Path, runs_in: Option<&Path>, program: &Path) -> Option<PathBuf> {
    if let Some(runs_in) = runs_in {
        return Some(runs_in.to_owned());
    }
    let root = fs::canonicalize(root).ok()?;
    (program.ancestors().skip(1))
        .take_while(|dir| dir.starts_with(&root))
        .find(|dir| dir.join("Cargo.toml").is_file())
        .map(Path::to_owned)
}

/// Finds the formatters of the toolchain used in `place`, for the project `trust` stands for, and makes sure
/// that oso's own is in its directory under `state`, oso's own. `env` names the variables that a build gets.
///
/// # Errors
///
/// Why Rust's values are shown without them, for a person.
pub(super) fn formatters(
    trust: &TrustedRoot,
    place: &Path,
    env: &[String],
    state: Option<&Path>,
) -> Result<Formatters, String> {
    let sysroot = sysroot(trust, place, env)?;
    let etc = usable(&sysroot, trust.path())?;
    let enums = enums(state.ok_or("oso has no directory of its own")?)?;
    // Whether the start can name them, as it is refused if it cannot.
    (Launch::lldb(&etc, &[], &etc).and_then(|launch| launch.with_rust(&etc, &enums)))
        .map_err(|_| format!("LLDB cannot be told the path {}", etc.display()))?;
    Ok(Formatters { etc })
}

/// The file of oso's formatter for enums under `state`, oso's own directory, written if it is not right.
///
/// # Errors
///
/// Why it cannot be used, for a person.
pub(super) fn enums(state: &Path) -> Result<PathBuf, String> {
    let dir = PrivateDir::open(state.join("debug").join("rust"))
        .map_err(|error| format!("the directory of oso's formatter cannot be used: {error}"))?;
    let path = dir.path().join(ENUMS_FILE);
    if !is_right(&path, ENUMS.as_bytes()).unwrap_or(false) {
        replace(dir.path(), ENUMS_FILE, |file| {
            file.write_all(ENUMS.as_bytes())
        })
        .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
    }
    Ok(path)
}

/// Where the formatters are in the toolchain at `sysroot`, links followed.
fn usable(sysroot: &Path, root: &Path) -> Result<PathBuf, String> {
    let none = || {
        format!(
            "the toolchain at {} has no formatters for LLDB",
            sysroot.display()
        )
    };
    let etc = fs::canonicalize(sysroot.join(ETC)).map_err(|_| none())?;
    let root = fs::canonicalize(root).map_err(|error| error.to_string())?;
    for file in FILES {
        let file = fs::canonicalize(etc.join(file)).map_err(|_| none())?;
        if !file.is_file() {
            return Err(none());
        }
        if file.starts_with(&root) {
            return Err(
                "the toolchain is in the project, and LLDB would run its formatters".into(),
            );
        }
    }
    Ok(etc)
}

/// Asks the `rustc` on `PATH`, never one in the project, where the toolchain used in `place` is.
fn sysroot(trust: &TrustedRoot, place: &Path, env: &[String]) -> Result<PathBuf, String> {
    let inherit: Vec<&str> = (CHOOSE.into_iter())
        .filter(|name| env.iter().any(|given| given == name))
        .collect();
    let executable = trusted_program("rustc", trust)?;
    let child = process::spawn(&Spawn {
        executable: &executable,
        args: &["--print".into(), "sysroot".into()],
        cwd: Some(place),
        project: Some(trust.path()),
        inherit: &inherit,
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: true,
        own_session: false,
        set: &[(NO_DOWNLOAD.0, OsStr::new(NO_DOWNLOAD.1))],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .map_err(|error| format!("rustc could not be started: {error}"))?;
    let run = Long::adopt(child, None).map_err(|error| error.to_string())?;
    path_in(&said(run, LIMIT)?).ok_or_else(|| "rustc did not say where its toolchain is".to_owned())
}

/// What `run` writes until it ends, within `limit` and [`MAX_SAID`]. Past either it is ended.
fn said(mut run: Long, limit: Duration) -> Result<Vec<u8>, String> {
    let begun = Instant::now();
    let (mut said, mut why) = (Vec::new(), None);
    loop {
        if why.is_none() && begun.elapsed() >= limit {
            why = Some("rustc took too long to say where its toolchain is");
            run.stop();
        }
        match run.next(POLL).map_err(|error| error.to_string())? {
            Next::Out(piece) if said.len() + piece.len() <= MAX_SAID => said.extend(piece),
            Next::Out(_) => {
                why = why.or(Some("rustc said more than a path"));
                run.stop();
            }
            Next::Quiet => {}
            Next::Ended(status) => {
                return match why {
                    Some(why) => Err(why.to_owned()),
                    None if status.success() => Ok(said),
                    None => Err("rustc has no toolchain for this project".to_owned()),
                };
            }
        }
    }
}

/// The one absolute path that `said` is, with the end of its line.
fn path_in(said: &[u8]) -> Option<PathBuf> {
    let line = std::str::from_utf8(said).ok()?;
    let line = line.strip_suffix('\n').unwrap_or(line);
    let line = line.strip_suffix('\r').unwrap_or(line);
    let path = Path::new(line);
    (path.is_absolute() && !line.contains(char::is_control)).then(|| path.to_owned())
}

#[cfg(all(test, unix))]
mod tests;
