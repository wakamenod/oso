//! What a worktree holds that exists only on this machine (ADR 0275, section 3): its commits on
//! no remote, whether its branch has an upstream, the stashes made on its branch, and whether
//! its repository has no remote at all. Read by a listing's job, all local, no network; none of
//! it refuses a removal, which keeps the branch and its commits. What git ignores there is
//! [`Looked::ignored`](super::checks::Looked::ignored), read by the same look.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; [`read`] and [`stashes`] run on a
//! worktree job's thread, through the git runner every worktree job uses.
//!
//! The stash is the repository's, shared by every worktree: a stash is counted for the branch
//! its subject names (`WIP on B: …`, `On B: …`), as `git stash` writes it.

use std::collections::HashMap;
use std::path::PathBuf;

use super::facts::RepoFacts;
use super::git::{MAX_LISTING, Repo};
use crate::git::{ListedWorktree, printable};

/// The most stash entries read.
const MAX_STASHES: &str = "1000";

/// The most ignored names a row shows, the rest counted.
const SHOWN_IGNORED: usize = 3;

/// The longest an ignored name is shown.
const MAX_NAME: usize = 60;

/// What a worktree holds on this machine only, besides its uncommitted files and what git
/// ignores.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Leftovers {
    /// The commits its `HEAD` holds that no remote-tracking branch does, `None` when they could
    /// not be counted or the repository has no remote.
    pub unpushed: Option<u32>,
    /// Whether its branch has an upstream, `None` when no branch is checked out.
    pub upstream: Option<bool>,
    /// The stash entries made on its branch.
    pub stashes: u32,
    /// Its repository has no remote: every commit is on this machine only.
    pub no_remote: bool,
}

impl Leftovers {
    /// What a row of `*Worktrees*` says of them and of `ignored`, `None` when nothing is left.
    /// The repository's want of a remote is said once, by the list's heading.
    pub fn words(&self, ignored: &[PathBuf]) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(unpushed @ 1..) = self.unpushed {
            let commits = if unpushed == 1 { "commit" } else { "commits" };
            let upstream = match self.upstream {
                Some(false) => " (no upstream)",
                _ => "",
            };
            parts.push(format!("{unpushed} {commits} on no remote{upstream}"));
        }
        match self.stashes {
            0 => {}
            1 => parts.push("1 stash".to_owned()),
            n => parts.push(format!("{n} stashes")),
        }
        if !ignored.is_empty() {
            let mut names: Vec<String> = (ignored.iter().take(SHOWN_IGNORED))
                .map(|path| printable(&path.display().to_string(), MAX_NAME))
                .collect();
            if ignored.len() > SHOWN_IGNORED {
                names.push(format!("(+{})", ignored.len() - SHOWN_IGNORED));
            }
            parts.push(format!("ignored: {}", names.join(", ")));
        }
        (!parts.is_empty()).then(|| parts.join("; "))
    }
}

/// The repository's stash entries, counted by the branch each was made on. Empty when there is
/// no stash or it cannot be read.
pub fn stashes(repo: &Repo) -> HashMap<String, u32> {
    let count = format!("--max-count={MAX_STASHES}");
    // No signature is checked: the subject is all that is read.
    let args = [
        "stash",
        "list",
        "-z",
        "--no-show-signature",
        "--format=%gs",
        count.as_str(),
    ];
    repo.run(&args, MAX_LISTING)
        .map(|out| by_branch(&out))
        .unwrap_or_default()
}

/// Stash subjects, NUL-separated as `-z` prints them, counted by the branch each names: `WIP on B: …` or `On B: …`, a
/// branch name never holding `:`. A subject of a detached `HEAD`, `(no branch)`, is not counted.
pub fn by_branch(bytes: &[u8]) -> HashMap<String, u32> {
    let mut counts = HashMap::new();
    let subjects = (bytes.split(|&b| b == 0))
        .map(|field| field.strip_prefix(b"\n").unwrap_or(field))
        .filter_map(|field| std::str::from_utf8(field).ok());
    for subject in subjects {
        let Some(rest) = (subject.strip_prefix("WIP on ")).or_else(|| subject.strip_prefix("On "))
        else {
            continue;
        };
        let Some((branch, _)) = rest.split_once(':') else {
            continue;
        };
        if !branch.is_empty() && branch != "(no branch)" {
            *counts.entry(branch.to_owned()).or_insert(0) += 1;
        }
    }
    counts
}

/// What the worktree `listed` of `repo` holds on this machine only, with the repository's
/// `facts` and its `stashes` by branch.
pub fn read(
    repo: &Repo,
    facts: &RepoFacts,
    listed: &ListedWorktree,
    stashes: &HashMap<String, u32>,
) -> Leftovers {
    let no_remote = facts.remotes.is_empty();
    let branch = listed.branch.as_deref();
    Leftovers {
        // With no remote, every commit is local: they are not counted, which would walk the
        // whole history.
        unpushed: match &listed.head {
            Some(head) if !no_remote => unpushed(repo, head),
            _ => None,
        },
        upstream: branch.map(|branch| facts.upstreams.contains(branch)),
        stashes: branch.and_then(|b| stashes.get(b)).copied().unwrap_or(0),
        no_remote,
    }
}

/// How many commits `head` holds that no remote-tracking branch does, if git can count them.
fn unpushed(repo: &Repo, head: &str) -> Option<u32> {
    // A commit id from git's own listing: only hex digits, so never read as an option.
    if head.is_empty() || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let out = repo
        .run(&["rev-list", "--count", head, "--not", "--remotes"], 64)
        .ok()?;
    String::from_utf8_lossy(&out).trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{Leftovers, by_branch};

    #[test]
    fn stashes_are_counted_by_the_branch_their_subject_names() {
        let out = b"WIP on feat: 1a2b3c4 work\0\nOn feat: kept aside\0\nOn other: x: y\0\n\
            WIP on (no branch): 1a2b3c4 z\0\nsomething else\0";
        let counts = by_branch(out);
        assert_eq!(counts.get("feat"), Some(&2));
        assert_eq!(counts.get("other"), Some(&1));
        assert_eq!(counts.len(), 2);
        assert!(by_branch(b"").is_empty());
    }

    #[test]
    fn the_words_name_what_is_left_and_nothing_when_nothing_is() {
        let none = Leftovers {
            unpushed: Some(0),
            upstream: Some(true),
            ..Leftovers::default()
        };
        assert_eq!(none.words(&[]), None);
        let some = Leftovers {
            unpushed: Some(2),
            upstream: Some(false),
            stashes: 1,
            no_remote: false,
        };
        let ignored: Vec<PathBuf> = [".env", "target/", "a\u{1b}[2J", "d"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let words = some.words(&ignored).unwrap();
        assert!(
            words.starts_with(
                "2 commits on no remote (no upstream); 1 stash; ignored: .env, target/, a"
            ),
            "{words}"
        );
        assert!(words.ends_with(", (+1)"), "{words}");
        assert!(!words.contains('\u{1b}'));
        let one = Leftovers {
            unpushed: Some(1),
            upstream: Some(true),
            stashes: 3,
            no_remote: false,
        };
        assert_eq!(
            one.words(&[]).as_deref(),
            Some("1 commit on no remote; 3 stashes")
        );
    }
}
