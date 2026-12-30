//! The fake agent started as opencode itself is, with no script named: a copy of it in a flow's directory, whose files
//! beside it say what it does (ADR 0341, step 7.4).
//!
//! Must not depend on: a file anywhere else.
//!
//! - `--version` prints the file `version`.
//! - `acp` does what `reader.json` says. As nothing reads its standard error, what goes there is added to
//!   `reader.read`, and its process id to `reader.pids`.
//!
//! With no such file it ends with 64, as one that is not a copy does.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use super::script::Script;

/// Does what the one argument `alone` asks.
pub fn play(alone: &OsStr) -> ExitCode {
    let done = std::env::current_exe().and_then(|exe| {
        let beside = |name: &str| exe.with_file_name(name);
        match alone.to_str() {
            Some("--version") => version(&beside("version")),
            Some("acp") => acp(&beside),
            _ => Ok(ExitCode::from(64)),
        }
    });
    done.unwrap_or(ExitCode::from(64))
}

fn version(file: &Path) -> io::Result<ExitCode> {
    io::stdout().write_all(&fs::read(file)?)?;
    Ok(ExitCode::SUCCESS)
}

fn acp(beside: &dyn Fn(&str) -> PathBuf) -> io::Result<ExitCode> {
    let text = fs::read_to_string(beside("reader.json"))?;
    let mut script = Script::parse(&text).map_err(io::Error::other)?;
    writeln!(added(&beside("reader.pids"))?, "{}", std::process::id())?;
    let mut read = added(&beside("reader.read"))?;
    let script_at = beside("reader.json");
    let dir = script_at.parent().unwrap_or(Path::new(""));
    Ok(super::serve(&mut script, dir, &mut read))
}

fn added(file: &Path) -> io::Result<File> {
    OpenOptions::new().create(true).append(true).open(file)
}
