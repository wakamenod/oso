//! `HEAD` as a commit is about to run, read again to compare with where it was when the commit
//! was asked for ([`commit::moved`]).
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; these run on the run thread,
//! with the plain git.
//!
//! - The check is made just before git starts. From there git itself holds `HEAD`: a commit
//!   reads it once as it begins and writes the new one only if `HEAD` is still that commit, so
//!   a move while the hooks run fails git, not the person's commit. That failure is read
//!   again afterwards and said as such, not as a hook's.

use std::ffi::OsStr;

use oso_core::editor::CommitKind;

use super::remotes::tip_of;
use crate::git::Git;
use crate::vcs::commit::{self, Head};

/// The most bytes of a ref's name read.
const MAX_REF: usize = 4096;

/// Where `HEAD` is now: its commit and the branch checked out.
pub(super) fn read(git: &Git) -> Result<Head, String> {
    let id = tip_of(git, "HEAD");
    let words: Vec<&OsStr> = ["symbolic-ref", "--quiet", "HEAD"]
        .into_iter()
        .map(OsStr::new)
        .collect();
    let out = git
        .output(&words, &[], MAX_REF)
        .map_err(|e| e.to_string())?;
    // `--quiet` makes a detached `HEAD` exit 1 with nothing said; anything else is a failure.
    let branch = match out.status.code() {
        Some(0) if !out.cut => {
            let name = out.stdout.strip_suffix(b"\n").unwrap_or(&out.stdout);
            Some(name.strip_prefix(b"refs/heads/").unwrap_or(name).to_vec())
        }
        Some(1) => None,
        _ => return Err(format!("cannot read HEAD: {}", out.stderr.trim())),
    };
    Ok(Head { id, branch })
}

/// Refuses the commit `kind`, asked for with `HEAD` at `was`, if `HEAD` moved since as
/// [`commit::moved`] says; `target` is a fixup's or a squash's commit, which must still be
/// under `HEAD`. Gives where `HEAD` is, which git begins on.
pub(super) fn check(
    git: &Git,
    kind: CommitKind,
    was: &Head,
    target: Option<&str>,
) -> Result<Head, String> {
    let now = read(git)?;
    let kept = match (target, now.id.as_deref()) {
        (Some(target), Some(id)) if was.branch == now.branch => under(git, target, id)?,
        _ => true,
    };
    commit::moved(kind, was, &now, kept).map_or(Ok(now), Err)
}

/// Why the commit `kind`, begun with `HEAD` at `began`, failed, if `HEAD` has moved since: the
/// hooks ran while it did, and git then refused to write the commit. `None` when `HEAD` is
/// still there, or cannot be read.
pub(super) fn moved_while_hooks_ran(git: &Git, kind: CommitKind, began: &Head) -> Option<String> {
    let now = read(git).ok()?;
    (now != *began).then(|| commit::moved_while_hooks_ran(kind, began, &now))
}

/// Whether the commit `target` is `head` or one of its ancestors.
fn under(git: &Git, target: &str, head: &str) -> Result<bool, String> {
    super::branch::check_id(target)?;
    let words: Vec<&OsStr> = ["merge-base", "--is-ancestor", target, head]
        .into_iter()
        .map(OsStr::new)
        .collect();
    let out = git
        .output(&words, &[], MAX_REF)
        .map_err(|e| e.to_string())?;
    match out.status.code() {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ => Err(format!("cannot tell where HEAD is: {}", out.stderr.trim())),
    }
}
