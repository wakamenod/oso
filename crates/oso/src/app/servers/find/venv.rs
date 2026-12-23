//! The Python environment a server is given in a worktree that has none (ADR 0347, Q4): the main
//! repository's `.venv`, by `VIRTUAL_ENV`. The caller finds the main repository, trusted and
//! recording the worktree back.
//!
//! Must not depend on: the UI thread or the editor; this looks at metadata alone, and reads and
//! runs nothing in an environment.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{Kind, judge};

/// An environment's directory, in a project's root.
const VENV: &str = ".venv";

/// The main repository `main`'s environment for the worktree at `root`, when the worktree has
/// nothing at `.venv`: a directory under the main repository, this user's, that no one else can
/// change, nor anything on the way to it, with a `pyvenv.cfg`, without which it is no
/// environment. `notes` says which it is, or why one that is there is not used.
pub(in crate::app::servers) fn main_venv(
    root: &Path,
    main: Option<&Path>,
    notes: &mut Vec<String>,
) -> Option<PathBuf> {
    let main = main?;
    // One that cannot be looked at may be there: the worktree's own is the server's to find.
    if !missing(&root.join(VENV)) || missing(&main.join(VENV)) {
        return None;
    }
    match checked(main) {
        Ok(venv) => {
            notes.push(format!(
                "no {VENV} here: the packages are the main repository's, in {}",
                venv.display()
            ));
            Some(venv)
        }
        Err(why) => {
            notes.push(format!(
                "the main repository's {} is not used: {why}",
                main.join(VENV).display()
            ));
            None
        }
    }
}

fn checked(main: &Path) -> Result<PathBuf, String> {
    // No owner or access list is read on Windows (ADR 0138, Windows).
    if cfg!(not(unix)) {
        return Err("an environment is not judged on this system yet".into());
    }
    let main = fs::canonicalize(main).map_err(|_| "its root cannot be read".to_owned())?;
    let venv = judge(&main, VENV, Kind::Directory)?;
    // ty tells the person that it failed to load the project when given one without.
    judge(&main, ".venv/pyvenv.cfg", Kind::File).map_err(|why| format!("its pyvenv.cfg: {why}"))?;
    Ok(venv)
}

/// Whether nothing is at `path`, a link that leads nowhere counting as something.
fn missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

#[cfg(all(test, unix))]
mod tests;
