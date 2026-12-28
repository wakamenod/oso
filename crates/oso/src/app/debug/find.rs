//! Which `lldb-dap` a debugging session starts (ADR 0371): the first there is of the developer
//! directory chosen, the Command Line Tools and `PATH`.
//!
//! Must not depend on: the editor's state, or a process: nothing is run to find one.
//!
//! - `PATH` is read without the project and the current directory, so no file of a project is one.

use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

/// The adapter's name, in a directory of programs.
const NAME: &str = "lldb-dap";

/// The adapter for a project at `root`.
///
/// # Errors
///
/// For a person, if there is none.
pub(super) fn adapter(root: &Path) -> Result<Executable, String> {
    first(&places()).map_or_else(
        || Executable::from_path(NAME, Some(root)).map_err(|_| none()),
        Ok,
    )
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
