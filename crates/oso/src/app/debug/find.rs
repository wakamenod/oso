//! Which `lldb-dap` a debugging session starts (ADR 0371): the one that the person's `[debug]` names, else the
//! first there is of the developer directory chosen, the Command Line Tools and `PATH`.
//!
//! Must not depend on: the editor's state, or a process: nothing is run to find one.
//!
//! - `PATH` is read without the project and the current directory, so no file of a project is one.
//! - One that `[debug]` names lies outside the project, links followed. If it cannot be taken, no other is.
//! - An end-to-end flow's stand-in, in a dev build, is the only one looked at: no flow comes to a real one.

use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

use crate::config::{LldbDap, expand};

/// The adapter's name, in a directory of programs.
const NAME: &str = "lldb-dap";

/// The adapter for a project at `root`, `own` being what `[debug]` says.
///
/// # Errors
///
/// For a person, if there is none.
pub(super) fn adapter(root: &Path, own: &LldbDap) -> Result<Executable, String> {
    match own {
        LldbDap::OfTheSystem => {}
        LldbDap::At(named) => {
            let home = oso_platform::privacy::home();
            let path = expand(named, home.as_deref())
                .ok_or("There is no home directory for [debug] lldb-dap")?;
            return persons(path, root);
        }
        LldbDap::Mistake => {
            return Err(
                "Nothing is debugged: [debug] lldb-dap in config.toml has a mistake".into(),
            );
        }
    }
    let on_path = || Executable::from_path(NAME, Some(root)).ok();
    find(stand_in().as_deref(), &places(), on_path).ok_or_else(none)
}

/// The person's own adapter at `path`, for a project at `root`.
///
/// # Errors
///
/// For a person, if it is no file that can be run, or lies in the project.
pub(super) fn persons(path: PathBuf, root: &Path) -> Result<Executable, String> {
    let said = |why: &str| {
        let path = oso_dap::limits::shown(&path.display().to_string(), 1024);
        format!("[debug] lldb-dap {why}: {path}")
    };
    let place = path.canonicalize().map_err(|_| said("is not there"))?;
    let root = (root.canonicalize()).map_err(|_| "The project's directory is not there")?;
    // A link in the project can be written by what runs there, wherever it leads now.
    let link = path.parent().and_then(|parent| parent.canonicalize().ok());
    if place.starts_with(&root) || link.is_none_or(|link| link.starts_with(&root)) {
        return Err(said("lies in the project, and oso starts none from there"));
    }
    Executable::absolute(&path).map_err(|_| said("is no file that can be run"))
}

/// The adapter: `only` if it is given, else the first of `places`, else the one `on_path`.
fn find(
    only: Option<&Path>,
    places: &[PathBuf],
    on_path: impl FnOnce() -> Option<Executable>,
) -> Option<Executable> {
    match only {
        Some(only) => Executable::absolute(only).ok(),
        None => first(places).or_else(on_path),
    }
}

/// A flow's stand-in, which `OSO_DEV_LLDB_DAP` names on every system, as an instance cannot be given a
/// `PATH`.
#[cfg(feature = "dev")]
fn stand_in() -> Option<PathBuf> {
    std::env::var_os("OSO_DEV_LLDB_DAP").map(PathBuf::from)
}

#[cfg(not(feature = "dev"))]
fn stand_in() -> Option<PathBuf> {
    None
}

/// Where the system keeps one, the likelier first.
#[cfg(target_os = "macos")]
fn places() -> Vec<PathBuf> {
    const TOOLS: &str = "/Library/Developer/CommandLineTools";
    (crate::app::servers::developer_dir().into_iter())
        .chain([PathBuf::from(TOOLS)])
        .map(|dir| dir.join("usr/bin").join(NAME))
        .collect()
}

#[cfg(not(target_os = "macos"))]
fn places() -> Vec<PathBuf> {
    Vec::new()
}

/// The first of `places` that can be run.
fn first(places: &[PathBuf]) -> Option<Executable> {
    (places.iter()).find_map(|place| Executable::absolute(place).ok())
}

fn none() -> String {
    let how = if cfg!(target_os = "macos") {
        "install Xcode or its Command Line Tools"
    } else {
        "install LLDB"
    };
    format!("There is no {NAME}: {how}")
}

#[cfg(all(test, unix))]
mod tests;
