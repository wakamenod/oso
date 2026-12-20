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

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use oso_core::project::same_place;

use super::super::facts::main_lines;
use super::super::git::{MAX_LISTING, MAX_NAMES, OpenPull, Repo, said};
use super::super::porcelain;
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::ReadAsked;

/// An open pull request, by its number, and the worktrees it may be of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tie {
    pub number: u64,
    pub worktrees: Vec<PathBuf>,
}

/// `branch` without `refs/heads/`.
pub(super) fn short(branch: &str) -> &str {
    branch.strip_prefix("refs/heads/").unwrap_or(branch)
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
    /// The remote `gh` was asked about.
    remote: String,
    /// The main lines, by their names there.
    mains: HashSet<String>,
    /// The one local branch that goes to each of the remote's branches, by upstream or push
    /// target; `None` where several do.
    goes: HashMap<String, Option<String>>,
    /// What the reflog of each held worktree's branch says, by the branch. One with no reflog
    /// is not there.
    pasts: HashMap<String, Past>,
}

/// A branch's past, as its reflog keeps it.
#[derive(Default)]
struct Past {
    /// What it was made from, as it was named.
    from: Option<String>,
    /// Whether it moved since it was made.
    moved: bool,
    /// The commits made on it.
    made: HashSet<String>,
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
        let args = [
            "for-each-ref",
            "--format=%(refname)%00%(upstream)%00%(push)%00",
            "refs/heads/",
        ];
        let out = repo.run(&args, MAX_LISTING).map_err(|e| said(&e))?;
        let mut goes: HashMap<String, Option<String>> = HashMap::new();
        for (name, targets) in porcelain::ref_targets(&out, MAX_NAMES) {
            for to in targets.iter().filter_map(|to| to.strip_prefix(&there)) {
                let local = short(&name);
                let one = (goes.entry(to.to_owned())).or_insert_with(|| Some(local.to_owned()));
                if one.as_deref() != Some(local) {
                    *one = None;
                }
            }
        }
        let names: Vec<String> = (held.iter())
            .map(|held| format!("refs/heads/{}", held.branch))
            .collect();
        let mut args = vec!["log", "-g", "--format=%gD%x00%H%x00%gs", "-z"];
        args.extend(names.iter().map(String::as_str));
        args.push("--");
        let out = repo.run(&args, MAX_LISTING).map_err(|e| said(&e))?;
        let mut pasts: HashMap<String, Past> = HashMap::new();
        for entry in porcelain::reflog(&out) {
            let past = pasts.entry(short(&entry.branch).to_owned()).or_default();
            match entry.made_from() {
                Some(from) => past.from = Some(from.to_owned()),
                None => past.moved = true,
            }
            if entry.is_work() {
                past.made.insert(entry.commit);
            }
        }
        Ok(Self {
            remote: remote.to_owned(),
            mains,
            goes,
            pasts,
        })
    }

    /// The worktrees of `held` that `pull`, one of `open`, may be of.
    fn of(&self, pull: &OpenPull, open: &[OpenPull], held: &[Held<'_>]) -> Vec<PathBuf> {
        // Where a branch goes, unless it was only made from there, or has a pull request of its
        // own name.
        if let Some(Some(local)) = self.goes.get(&pull.branch)
            && !self.cut_from(local, &pull.branch)
            && !open.iter().any(|other| other.branch == *local)
            && let Some(held) = held.iter().find(|held| held.branch == local)
        {
            return vec![held.worktree.path.clone()];
        }
        let Some(head) = &pull.head else {
            return Vec::new();
        };
        (held.iter())
            .filter(|held| {
                let Some(past) = self.pasts.get(held.branch) else {
                    return held.worktree.commit.as_ref() == Some(head);
                };
                if past.made.contains(head) {
                    return true;
                }
                let there = past.moved && held.worktree.commit.as_ref() == Some(head);
                there && !self.cut_from(held.branch, &pull.branch)
            })
            .map(|held| held.worktree.path.clone())
            .collect()
    }

    /// Whether local branch `local` was made from the remote's branch `branch`, or from the
    /// local one of that name.
    fn cut_from(&self, local: &str, branch: &str) -> bool {
        let from = self.pasts.get(local).and_then(|past| past.from.as_deref());
        from.is_some_and(|from| {
            let from = from.strip_prefix("refs/remotes/").unwrap_or(short(from));
            let there =
                (from.strip_prefix(self.remote.as_str())).and_then(|rest| rest.strip_prefix('/'));
            from == branch || there == Some(branch)
        })
    }
}
