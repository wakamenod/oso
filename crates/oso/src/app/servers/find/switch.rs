//! The server of a project's own OCaml switch, `_opam` in its root, which starts with its own
//! directory first in its `PATH`: it finds `dune` and `ocamlformat` there by name (ADR 0378).
//!
//! Must not depend on: the UI thread or the editor; this looks at metadata alone, and reads and
//! runs nothing in a switch.

use std::env;
use std::fs;
use std::path::Path;

use oso_platform::process::Executable;

use super::{Kind, judge};
use crate::config::InProject;

/// The program `choice` names in the switch under the canonical `root`, with its directory first in
/// its `PATH`; or why it may not run, for a person.
///
/// The switch and its directory of programs are directories and no links, this user's, that no one
/// else can change, and the program leads to such a file under the root. It is run by its own name
/// there, so that the directory that comes first is the switch's. What else lies there is not looked
/// at: security.md says so.
pub(super) fn server(choice: &InProject, root: &Path) -> Result<Executable, String> {
    let bin = Path::new(choice.dir);
    let mut directories: Vec<&Path> = bin.ancestors().collect();
    // The root itself, by an empty name.
    directories.pop();
    for directory in directories.into_iter().rev() {
        let named = directory.display().to_string();
        let own = fs::symlink_metadata(root.join(directory))
            .map_err(|_| format!("{named} is not there"))?;
        if !own.is_dir() {
            return Err(format!("{named} is no directory"));
        }
        judge(root, &named, Kind::Directory).map_err(|why| format!("{named}: {why}"))?;
    }
    judge(
        root,
        &format!("{}/{}", choice.dir, choice.program),
        Kind::File,
    )?;
    let bin = root.join(bin);
    // `PATH` cannot hold a directory with its separator in the name.
    if env::join_paths([&bin]).is_err() {
        return Err("a PATH cannot name its directory, which has a `:` in its path".into());
    }
    let program = Executable::absolute(bin.join(choice.program)).map_err(|why| why.to_string())?;
    Ok(program.with_its_directory_first())
}

#[cfg(all(test, unix))]
mod tests;
