//! Which worktree a pull request's head is checked out in (ADR 0321, "The head's worktree by its
//! commit, as amended"): the one answer for the look before a review opens, the review's new side
//! and where its comments go (ADR 0122, step 12b), and where a pull request's checks and threads
//! are sent (ADR 0127, step 6b).
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread, nor on what uses it; it runs on
//! the threads that run git, and waits for git. It asks `gh` nothing and fetches nothing.

use std::path::{Path, PathBuf};

use oso_core::project::same_place;

use super::ties::{Ties, is_main_line};
use super::{Git, GitError, Id, list_worktrees};

/// The most worktrees of one kind whose commits git is asked about.
const MAX_CANDIDATES: usize = 4;

/// The head of a pull request, not a fork's.
pub(crate) struct PullHead<'a> {
    pub(crate) branch: &'a str,
    pub(crate) commit: &'a Id,
    /// The branch it merges into.
    pub(crate) base: &'a str,
}

/// Where a pull request's head is checked out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum PullPlace {
    At {
        /// The worktree's top, git's own for the one git runs in.
        path: PathBuf,
        /// It is the one git runs in.
        here: bool,
        /// Only its commit says so, and neither its branch's name nor where that goes.
        by_commit: bool,
    },
    /// In none.
    Nowhere,
    /// A worktree is on its branch, or on one that goes there, but holds another commit.
    NotHeld,
    /// Several fit as well as each other, and git runs in none of them.
    Several,
}

/// A worktree git lists, with the commit checked out.
struct Tree {
    path: PathBuf,
    here: bool,
    branch: Option<String>,
    tip: Id,
}

/// Where `head` is checked out, asked in a worktree on branch `on`, if any, of the repository
/// whose pull requests are those of `remote`. The first of these that a worktree fits:
///
/// 1. it is on a branch of the head's name, and holds its commit;
/// 2. its branch goes to the head's, or made its commit, and it is at that commit;
/// 3. the same, and it holds that commit;
/// 4. it is at that commit, alone, and not on the branch merged into.
///
/// A main line's is told by name only, as each worktree just cut from it is at its commit.
///
/// # Errors
///
/// If git cannot say which commit is checked out here, and [`GitError::Stopped`] once `stopped`.
pub(crate) fn pull_place(
    git: &Git,
    (remote, on): (&str, Option<&str>),
    head: &PullHead<'_>,
    stopped: &mut dyn FnMut() -> bool,
) -> Result<PullPlace, GitError> {
    let mut holds = |tip: &Id| -> Result<bool, GitError> {
        if tip == head.commit {
            return Ok(true);
        }
        if stopped() {
            return Err(GitError::Stopped);
        }
        let held = git.is_ancestor(head.commit.as_str(), tip.as_str());
        Ok(held.unwrap_or(false))
    };
    let top = git.top();
    let mut named = on == Some(head.branch);
    if named
        && let Some(tip) = git.resolve("HEAD", "commit")?
        && holds(&tip)?
    {
        return Ok(PullPlace::At {
            path: top.to_path_buf(),
            here: true,
            by_commit: false,
        });
    }
    let trees = trees(git, top);
    let by_name = |tree: &&Tree| !tree.here && tree.branch.as_deref() == Some(head.branch);
    for tree in trees.iter().filter(by_name).take(MAX_CANDIDATES) {
        named = true;
        if holds(&tree.tip)? {
            return Ok(tree.place(false));
        }
    }
    let nowhere = |named: bool| match named {
        true => PullPlace::NotHeld,
        false => PullPlace::Nowhere,
    };
    if is_main_line(git, remote, head.branch) {
        return Ok(nowhere(named));
    }
    let branches: Vec<&str> = (trees.iter())
        .filter_map(|tree| tree.branch.as_deref())
        .collect();
    let ties = Ties::read(git, remote, &branches)
        .inspect_err(|e| log::debug!("a pull request's worktree is told by name alone: {e}"))
        .ok();
    let goes = ties.as_ref().and_then(|ties| ties.goes_to(head.branch));
    let goes_there = |tree: &Tree| goes.is_some() && tree.branch.as_deref() == goes;
    let made = |tree: &Tree| {
        let past = tree.branch.as_deref().and_then(|b| ties.as_ref()?.past(b));
        past.is_some_and(|past| past.made(head.commit.as_str()))
    };
    let tied: Vec<&Tree> = (trees.iter())
        .filter(|tree| goes_there(tree) || made(tree))
        .collect();
    let at = |tree: &&Tree| tree.tip == *head.commit;
    let mut fit: Vec<&Tree> = tied.iter().copied().filter(at).collect();
    if fit.is_empty() {
        for tree in tied.iter().take(MAX_CANDIDATES) {
            if holds(&tree.tip)? {
                fit.push(tree);
            }
        }
    }
    if !fit.is_empty() {
        let best = (fit.iter().find(|tree| tree.here))
            .or_else(|| fit.iter().find(|tree| goes_there(tree)))
            .or(fit.first().filter(|_| fit.len() == 1));
        return Ok(best.map_or(PullPlace::Several, |tree| tree.place(false)));
    }
    named |= tied.iter().any(|tree| goes_there(tree));
    let mut alone = (trees.iter())
        .filter(at)
        .filter(|tree| tree.branch.as_deref() != Some(head.base));
    Ok(match (alone.next(), alone.next()) {
        (Some(tree), None) => tree.place(true),
        (Some(_), Some(_)) => PullPlace::Several,
        (None, _) => nowhere(named),
    })
}

impl Tree {
    fn place(&self, by_commit: bool) -> PullPlace {
        PullPlace::At {
            path: self.path.clone(),
            here: self.here,
            by_commit,
        }
    }
}

/// The worktrees git lists that are there and have a commit checked out, the one at `top` called
/// as git was told; none when git cannot list them.
fn trees(git: &Git, top: &Path) -> Vec<Tree> {
    let listed = list_worktrees(git).unwrap_or_else(|e| {
        log::debug!("a pull request's head is looked for here alone: {e}");
        Vec::new()
    });
    (listed.into_iter())
        .filter(|listed| !listed.bare && !listed.prunable)
        .filter_map(|listed| {
            // A branch with no commit yet is listed at a commit of zeros.
            let tip = (listed.head.as_deref()).filter(|tip| tip.bytes().any(|b| b != b'0'))?;
            let here = same_place(&listed.path, top);
            Some(Tree {
                tip: Id::parse(tip.as_bytes())?,
                path: if here { top.to_path_buf() } else { listed.path },
                here,
                branch: listed.branch.filter(|branch| !branch.is_empty()),
            })
        })
        .collect()
}
