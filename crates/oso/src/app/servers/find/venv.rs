//! The Python environment a server is given in a worktree that has none (ADR 0347, Q4): the main
//! repository's `.venv`, by `VIRTUAL_ENV`. The caller finds the main repository, trusted and
//! recording the worktree back. And the interpreter of a project's own environment, for a run of its
//! tests, and a program of a package's (ADR 0361, step 5).
//!
//! Must not depend on: the UI thread or the editor; this looks at metadata alone, and reads and
//! runs nothing in an environment.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use oso_platform::privacy::{Writers, is_this_users, who_can_change};
use oso_platform::process::Executable;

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

/// The interpreter of the environment at `root`, an existing one, by its link's own path: Python finds
/// the environment by the `pyvenv.cfg` beside the link. Or why it may not run, for a person.
///
/// `.venv` and its `bin` are directories and no links, and with the `pyvenv.cfg` and the link itself
/// this user's, which no one else can change. The link mostly leads out of the root, to the Python
/// it was made with: there a regular file is taken that only this user, root or a group may
/// change, and the way to it, as Homebrew's own directory is its group's to write.
/// `whose` it is begins the reason, as "the project's".
pub(in crate::app) fn interpreter(root: &Path, whose: &str) -> Result<Executable, String> {
    let inner = |why: String| format!("{whose} {VENV} is not used: {why}");
    checked(root).map_err(inner)?;
    let root = fs::canonicalize(root).map_err(|_| inner("its root cannot be read".into()))?;
    let bin = root.join(VENV).join("bin");
    for directory in [&root.join(VENV), &bin] {
        if !fs::symlink_metadata(directory).is_ok_and(|of| of.is_dir()) {
            return Err(inner(format!("{} is no directory", directory.display())));
        }
    }
    judge(&root, ".venv/bin", Kind::Directory).map_err(|why| inner(format!("its bin: {why}")))?;
    let link = bin.join("python");
    let python = |why: &str| inner(format!("its python: {why}"));
    let own = fs::symlink_metadata(&link).map_err(|_| python("it is not there"))?;
    if !is_this_users(&own) {
        return Err(python("another user owns it"));
    }
    let target = fs::canonicalize(&link).map_err(|_| python("it leads nowhere"))?;
    let judged = who_can_change(&link).map_err(|_| python("it cannot be read"))?;
    if !judged.metadata.is_file() {
        return Err(python("it is not a regular file"));
    }
    let most = if target.starts_with(&root) {
        Writers::Nobody
    } else {
        Writers::Group
    };
    if judged.file.max(judged.way) > most {
        return Err(python("others can change it, or the way to it"));
    }
    Executable::absolute(link).map_err(|_| python("it cannot be run"))
}

/// The program at `relative` under `root`, as `node_modules/.bin/vitest`, if it passes the check of a
/// server's there ([`judge`]): the file that its links lead to. Or why it may not run, for a person.
pub(in crate::app) fn of_package(root: &Path, relative: &str) -> Result<Executable, String> {
    // No owner or access list is read on Windows, and what is there is a script for a shell.
    if cfg!(not(unix)) {
        return Err("a project's own program is not judged on this system yet".into());
    }
    let root = fs::canonicalize(root).map_err(|_| "its root cannot be read".to_owned())?;
    let program = judge(&root, relative, Kind::File)?;
    Executable::absolute(program).map_err(|_| "it cannot be run".into())
}

/// Whether something is at `.venv` in `root`, or may be: one that cannot be looked at counts.
pub(in crate::app) fn has_venv(root: &Path) -> bool {
    !missing(&root.join(VENV))
}

/// Whether nothing is at `path`, a link that leads nowhere counting as something.
fn missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
}

#[cfg(all(test, unix))]
mod tests;
