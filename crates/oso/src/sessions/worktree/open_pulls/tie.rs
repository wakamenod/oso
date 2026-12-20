//! Which worktree an open pull request may be of when its head branch is not the name of a
//! worktree's branch (ADR 0243, as amended): work pushed under another name, as `git push origin
//! fix:fix-v2` does.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread
//! and waits for its runs, each bounded as any of a worktree job's is.
//!
//! - **By where the branch goes:** the one local branch whose upstream or push target is the
//!   pull request's head branch, unless it was made from there: git calls the branch it was cut
//!   from its upstream too.
//! - **Else by commit:** a branch that made the pull request's head commit, as its reflog says,
//!   or one that moved since it was made and stands at that commit.
//! - A pull request whose head branch some worktree, or the main checkout, is on is that one's;
//!   one the record calls open keeps its place there; and a main line's is tied by name only.
//! - Only worktrees the open spaces hold are looked at, each on a branch. Nothing is fetched.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use oso_core::project::same_place;

use super::super::facts::main_lines;
use super::super::git::{OpenPull, Repo, said};
use crate::git::ties::{Ties, short};
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::ReadAsked;

/// An open pull request, by its number, and the worktrees it may be of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tie {
    pub number: u64,
    pub worktrees: Vec<PathBuf>,
}

/// The worktrees, of those `asked` says the open spaces hold among `listed`, that each pull
/// request of `open` may be of, where its head branch's name does not say: `remote` is the
/// remote `gh` was asked about, and `landing` the landing branches set for `repo`. None when
/// git cannot say, which is logged: names alone then tie.
pub fn read(
    repo: &Repo,
    (remote, landing): (&str, Option<&[String]>),
    asked: &ReadAsked,
    open: &[OpenPull],
    listed: &[Worktree],
) -> Vec<Tie> {
    let taken: HashSet<&str> = (listed.iter())
        .filter_map(|worktree| worktree.branch.as_deref().map(short))
        .collect();
    let untied: Vec<&OpenPull> = (open.iter())
        .filter(|pull| !asked.open.contains(&pull.number) && !taken.contains(pull.branch.as_str()))
        .collect();
    let held: Vec<Held<'_>> = (listed.iter())
        .filter(|w| !w.primary && asked.held.iter().any(|path| same_place(path, &w.path)))
        .filter_map(|worktree| {
            let branch = short(worktree.branch.as_deref()?);
            (!branch.is_empty()).then_some(Held { worktree, branch })
        })
        .collect();
    if untied.is_empty() || held.is_empty() {
        return Vec::new();
    }
    let refs = match Refs::read(repo, remote, landing, &held) {
        Ok(refs) => refs,
        Err(why) => {
            log::info!("pull requests are tied to worktrees by branch name only: {why}");
            return Vec::new();
        }
    };
    (untied.into_iter())
        .filter(|pull| !refs.mains.contains(&pull.branch))
        .filter_map(|pull| {
            let worktrees = refs.of(pull, open, &held);
            (!worktrees.is_empty()).then_some(Tie {
                number: pull.number,
                worktrees,
            })
        })
        .collect()
}

/// Whether a worktree of `listed` that the spaces hold has no open pull request: none the record
/// keeps, as `asked` says, nor one of `open` by its branch's name or by `ties`. One on no branch
/// or on a main line is not looked at, nor any when git cannot say which those are.
pub fn lacks_one(
    repo: &Repo,
    landing: Option<&[String]>,
    asked: &ReadAsked,
    (open, ties): (&[OpenPull], &[Tie]),
    listed: &[Worktree],
) -> bool {
    let tied = |path: &Path| {
        let mut worktrees = ties.iter().flat_map(|tie| &tie.worktrees);
        worktrees.any(|tied| same_place(tied, path))
    };
    let lacking: Vec<&str> = (listed.iter())
        .filter(|w| !w.primary && asked.lacking.iter().any(|path| same_place(path, &w.path)))
        .filter(|w| !tied(&w.path))
        .filter_map(|w| w.branch.as_deref().map(short))
        .filter(|branch| !branch.is_empty() && !open.iter().any(|pull| pull.branch == *branch))
        .collect();
    if lacking.is_empty() {
        return false;
    }
    let mains = main_lines(repo, landing).unwrap_or_default();
    // `refs/remotes/REMOTE/BRANCH`
    let main = |branch: &str| {
        mains
            .iter()
            .any(|name| name.splitn(4, '/').nth(3) == Some(branch))
    };
    lacking.iter().any(|branch| !main(branch))
}

/// A linked worktree an open space holds, on `branch`.
struct Held<'a> {
    worktree: &'a Worktree,
    branch: &'a str,
}

/// What the repository's refs say of the local branches.
struct Refs {
    /// The main lines, by their names at the remote `gh` was asked about.
    mains: HashSet<String>,
    ties: Ties,
}

impl Refs {
    fn read(
        repo: &Repo,
        remote: &str,
        landing: Option<&[String]>,
        held: &[Held<'_>],
    ) -> Result<Self, String> {
        let there = format!("refs/remotes/{remote}/");
        let mains = (main_lines(repo, landing)?.iter())
            .filter_map(|name| name.strip_prefix(&there))
            .map(str::to_owned)
            .collect();
        let branches: Vec<&str> = held.iter().map(|held| held.branch).collect();
        let ties = Ties::read(repo.git(), remote, &branches).map_err(|e| said(&e))?;
        Ok(Self { mains, ties })
    }

    /// The worktrees of `held` that `pull`, one of `open`, may be of.
    fn of(&self, pull: &OpenPull, open: &[OpenPull], held: &[Held<'_>]) -> Vec<PathBuf> {
        // Where a branch goes, unless it was only made from there, or has a pull request of its
        // own name.
        if let Some(local) = self.ties.goes_to(&pull.branch)
            && !open.iter().any(|other| other.branch == local)
            && let Some(held) = held.iter().find(|held| held.branch == local)
        {
            return vec![held.worktree.path.clone()];
        }
        let Some(head) = &pull.head else {
            return Vec::new();
        };
        (held.iter())
            .filter(|held| {
                let Some(past) = self.ties.past(held.branch) else {
                    return held.worktree.commit.as_ref() == Some(head);
                };
                if past.made(head) {
                    return true;
                }
                let there = past.moved && held.worktree.commit.as_ref() == Some(head);
                there && !self.ties.cut_from(held.branch, &pull.branch)
            })
            .map(|held| held.worktree.path.clone())
            .collect()
    }
}
