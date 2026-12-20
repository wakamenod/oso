//! What the repository's refs and reflogs say of its local branches: which remote branch each
//! goes to, what it was cut from and which commits were made on it. By these a pull request whose
//! head branch has another name than the local one is tied to a worktree: of a space (ADR 0243,
//! as amended) and as the place its head is checked out in (ADR 0321, as amended).
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread, nor on what uses it; it runs on
//! the threads that run git, and waits for git, each run bounded. The parsers are plain functions
//! over bytes: git's output is untrusted, so none panics, and every list has a bound.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;

use super::{Git, GitError};

/// The most bytes of a listing of refs or of reflogs kept.
const MAX_LISTING: usize = 4 * 1024 * 1024;
/// The most refs kept.
const MAX_NAMES: usize = 10_000;
/// Names of a remote's branches that are main lines, the better first.
pub(crate) const MAIN_BRANCHES: [&str; 3] = ["main", "master", "develop"];

/// `branch` without `refs/heads/`.
pub(crate) fn short(branch: &str) -> &str {
    branch.strip_prefix("refs/heads/").unwrap_or(branch)
}

/// Whether `branch` of `remote` is a main line by its name, or what the remote's `HEAD` names as
/// this clone knows it.
pub(crate) fn is_main_line(git: &Git, remote: &str, branch: &str) -> bool {
    if MAIN_BRANCHES.contains(&branch) {
        return true;
    }
    let head = format!("refs/remotes/{remote}/HEAD");
    let named = git.line(&["symbolic-ref", "--quiet", &head]);
    named.is_some_and(|named| named == format!("refs/remotes/{remote}/{branch}"))
}

/// What ties local branches to a remote's.
pub(crate) struct Ties {
    /// The remote pull requests are asked about.
    remote: String,
    /// The one local branch that goes to each of the remote's branches, by upstream or push
    /// target; `None` where several do.
    goes: HashMap<String, Option<String>>,
    /// What the reflog of each branch asked about says, by the branch. One with no reflog is not
    /// there.
    pasts: HashMap<String, Past>,
}

/// A branch's past, as its reflog keeps it.
#[derive(Default)]
pub(crate) struct Past {
    /// What it was made from, as it was named.
    from: Option<String>,
    /// Whether it moved since it was made.
    pub(crate) moved: bool,
    /// The commits made on it.
    made: HashSet<String>,
}

impl Past {
    /// Whether `commit` was made on the branch.
    pub(crate) fn made(&self, commit: &str) -> bool {
        self.made.contains(commit)
    }
}

impl Ties {
    /// Where the local branches go at `remote`, and the pasts of those of `branches`, by their
    /// short names, which must exist.
    ///
    /// # Errors
    ///
    /// If git cannot say.
    pub(crate) fn read(git: &Git, remote: &str, branches: &[&str]) -> Result<Self, GitError> {
        let run = |args: &[&str]| {
            let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
            git.run(&args, &[], MAX_LISTING)
        };
        let there = format!("refs/remotes/{remote}/");
        let out = run(&[
            "for-each-ref",
            "--format=%(refname)%00%(upstream)%00%(push)%00",
            "refs/heads/",
        ])?;
        let mut goes: HashMap<String, Option<String>> = HashMap::new();
        for (name, targets) in ref_targets(&out, MAX_NAMES) {
            for to in targets.iter().filter_map(|to| to.strip_prefix(&there)) {
                let local = short(&name);
                let one = (goes.entry(to.to_owned())).or_insert_with(|| Some(local.to_owned()));
                if one.as_deref() != Some(local) {
                    *one = None;
                }
            }
        }
        let mut pasts: HashMap<String, Past> = HashMap::new();
        // With no branch named, git would read `HEAD`'s reflog.
        if !branches.is_empty() {
            let names: Vec<String> = (branches.iter())
                .map(|branch| format!("refs/heads/{branch}"))
                .collect();
            let mut args = vec!["log", "-g", "--format=%gD%x00%H%x00%gs", "-z"];
            args.extend(names.iter().map(String::as_str));
            args.push("--");
            for entry in reflog(&run(&args)?) {
                let past = pasts.entry(short(&entry.branch).to_owned()).or_default();
                match entry.made_from() {
                    Some(from) => past.from = Some(from.to_owned()),
                    None => past.moved = true,
                }
                if entry.is_work() {
                    past.made.insert(entry.commit);
                }
            }
        }
        Ok(Self {
            remote: remote.to_owned(),
            goes,
            pasts,
        })
    }

    /// The one local branch that goes to the remote's branch `branch`, unless it was only cut
    /// from there: git calls the branch one was cut from its upstream too.
    pub(crate) fn goes_to(&self, branch: &str) -> Option<&str> {
        let local = self.goes.get(branch)?.as_deref()?;
        (!self.cut_from(local, branch)).then_some(local)
    }

    /// What the reflog of local branch `local` says, if it was asked about and has one.
    pub(crate) fn past(&self, local: &str) -> Option<&Past> {
        self.pasts.get(local)
    }

    /// Whether local branch `local` was made from the remote's branch `branch`, or from the
    /// local one of that name.
    pub(crate) fn cut_from(&self, local: &str, branch: &str) -> bool {
        let from = self.pasts.get(local).and_then(|past| past.from.as_deref());
        from.is_some_and(|from| {
            let from = from.strip_prefix("refs/remotes/").unwrap_or(short(from));
            let there =
                (from.strip_prefix(self.remote.as_str())).and_then(|rest| rest.strip_prefix('/'));
            from == branch || there == Some(branch)
        })
    }
}

/// The lines of `git for-each-ref --format=%(refname)%00%(upstream)%00%(push)%00`: each ref's
/// full name and the refs it names after it, the empty ones left out. Lines without a name or
/// not in UTF-8 are dropped. At most `max`.
fn ref_targets(bytes: &[u8], max: usize) -> Vec<(String, Vec<String>)> {
    bytes
        .split(|&b| b == b'\n')
        .filter_map(|line| {
            let line = std::str::from_utf8(line).ok()?;
            let mut fields = line.split('\0');
            let name = fields.next().filter(|name| !name.is_empty())?;
            let targets = fields.filter(|to| !to.is_empty()).map(str::to_owned);
            Some((name.to_owned(), targets.collect()))
        })
        .take(max)
        .collect()
}

/// An entry of a branch's reflog.
#[derive(Clone, Debug, PartialEq, Eq)]
struct LogEntry {
    /// The branch's full name.
    branch: String,
    /// What it was moved to.
    commit: String,
    /// What moved it, in git's words.
    subject: String,
}

impl LogEntry {
    /// What the branch was made from, as it was named then, if this entry made it.
    fn made_from(&self) -> Option<&str> {
        self.subject.strip_prefix("branch: Created from ")
    }

    /// Whether the entry's commit was made on the branch: a commit, a cherry-pick, a revert, an
    /// applied patch, a merge that made one, or a rebase that left work on what it was onto. A
    /// fast-forward, a reset and the branch's own making only move it to another's.
    fn is_work(&self) -> bool {
        let subject = self.subject.as_str();
        let starts = ["commit", "cherry-pick", "revert", "am:"];
        if subject == "cherry-pick: fast-forward" {
            return false;
        }
        if starts.iter().any(|start| subject.starts_with(start)) {
            return true;
        }
        match subject.rsplit_once(" onto ") {
            Some((what, onto)) => {
                let finished = what.contains("(finish):") || what.starts_with("rebase finished:");
                finished && onto != self.commit
            }
            None => subject.contains(": Merge made by "),
        }
    }
}

/// The entries of `git log -g --format=%gD%x00%H%x00%gs -z BRANCH...`, newest first for each
/// branch; one not in UTF-8, or of no branch, is dropped.
fn reflog(bytes: &[u8]) -> Vec<LogEntry> {
    let fields: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    (fields.chunks_exact(3))
        .filter_map(|entry| {
            let text = |at: usize| std::str::from_utf8(entry[at]).ok();
            // `refs/heads/B@{0}`, or a date between the braces.
            let (branch, _) = text(0)?.trim_start_matches('\n').rsplit_once("@{")?;
            Some(LogEntry {
                branch: branch.to_owned(),
                commit: text(1)?.to_owned(),
                subject: text(2)?.to_owned(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
