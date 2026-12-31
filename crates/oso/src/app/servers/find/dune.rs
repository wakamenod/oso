//! Whether dune would leave a project out of its own build, as it takes its root from above it (ADR
//! 0378): so in a worktree in `.claude/worktrees` of its main repository.
//!
//! Must not depend on: the UI thread or the editor; this looks at names alone, and reads no file.

use std::fs;
use std::path::{Path, PathBuf};

/// The most directories above a project that are looked at.
const MAX_ABOVE: usize = 64;

/// `root`, for dune to be told that it is its root; `None` where dune finds the right one by itself.
///
/// From where it starts dune goes up to `/`, and takes the outermost directory with a
/// `dune-workspace`, else the outermost with a `dune-project`. Below that it passes over each
/// directory whose name starts with `.` or `_`. So a project under such a one is in no build at all,
/// unless it is the root. One under other names is built as a part of the root, and stays so.
pub(in crate::app::servers) fn dune_root(root: &Path) -> Option<PathBuf> {
    let root = fs::canonicalize(root).ok()?;
    let has = |directory: &Path, name: &str| fs::symlink_metadata(directory.join(name)).is_ok();
    let outermost = |name: &str| {
        let above = root.ancestors().take(MAX_ABOVE);
        above.filter(|directory| has(directory, name)).last()
    };
    // One that is no dune project itself may hold several, which one root would not serve.
    if !has(&root, "dune-workspace") && !has(&root, "dune-project") {
        return None;
    }
    let taken = outermost("dune-workspace").or_else(|| outermost("dune-project"))?;
    let between = root.strip_prefix(taken).ok()?;
    let passed_over = between.iter().any(|name| {
        let name = name.as_encoded_bytes();
        name.starts_with(b".") || name.starts_with(b"_")
    });
    passed_over.then_some(root)
}

#[cfg(test)]
mod tests;
