//! What `compile` offers in a dune project (ADR 0361, step 10; ADR 0378): its build and its tests.
//!
//! Must not depend on: the editor, threads or processes. It looks at the disk under the root alone, so it is
//! called off the UI thread.
//!
//! - **dune's root** is the outermost directory above the file with a `dune-workspace`, else with a
//!   `dune-project`, as dune has it, but no higher than the project's own root. dune itself goes on up from
//!   there: in a worktree inside its main repository it would build that one. So it is told its root, `--root .`.
//! - **Which dune:** the one of the switch in the project's root if anything is at `_opam`, else the one on `PATH`. A
//!   switch that fails a check is a reason why nothing runs, and no other dune runs in its place: another
//!   compiler's tests can say what is not so.

use std::path::Path;

use super::offered::inside;
use super::program::Program;
use crate::app::servers::has_switch;

/// The most directories looked in above a file.
const MAX_ABOVE: usize = 64;

/// The words of its build and of its tests.
pub(super) const ALL: [&[&str]; 2] = [&["build", "--root", "."], &["test", "--root", "."]];

/// dune's root for a file in `from`, in the project at `root`, whose real path is `real`, and the file that says so.
pub(super) fn dune_root<'a>(
    root: &Path,
    real: &Path,
    from: &'a Path,
) -> Option<(&'a Path, &'static str)> {
    let above = || {
        let above = from.ancestors().take(MAX_ABOVE);
        above.take_while(|directory| directory.starts_with(root))
    };
    ["dune-workspace", "dune-project"]
        .into_iter()
        .find_map(|name| {
            let is_there = |directory: &&Path| {
                inside(&directory.join(name), real).is_some_and(|file| file.is_file())
            };
            above().filter(is_there).last().map(|found| (found, name))
        })
}

/// The dune of the project at `root`.
pub(super) fn dune(root: &Path) -> Program {
    if has_switch(root) {
        Program::Dune
    } else {
        Program::Named("dune")
    }
}
