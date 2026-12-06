//! Whether a worktree's branch is merged, the fifth check before `worktree-remove` (ADR 0121),
//! which asks the person when it is not (ADR 0220), naming what only the branch holds:
//! by ancestry against the remotes' main branches as they were last fetched, else by a merged
//! pull request `gh` knows of, which covers squash merges. Nothing is fetched.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree
//! job's thread.
//!
//! - **Ancestry:** the branch's reflog shows a commit made on it, and its tip is in
//!   `refs/remotes/R/main`, `master`, `develop`, or the branch `refs/remotes/R/HEAD` points to,
//!   for any remote R. A branch with no commit of its own is not merged (the author's choice).
//! - **A pull request:** asked only for a branch whose work went to a remote (a remote branch
//!   of its name, or an upstream): `gh pr list --head BRANCH --state merged` for the first
//!   remote whose address names a GitHub repository, `origin` first. One merged into such a
//!   branch whose head commit is the tip, or a commit here that the tip leads to. With nothing
//!   fetched a squash's merge commit never holds the tip, so what was merged is told by its head.
//! - No remote, a branch never pushed, or no `gh` when ancestry is not enough: not merged,
//!   saying which.
//! - **A session's work** at a turn's end ([`work_merged`]): its review snapshot is the tree of
//!   the commit checked out, on a branch ancestry alone finds merged, so a merged session is not
//!   ready for review (ADR 0121, "Merged work is not ready for review, as amended").

use std::collections::HashSet;
use std::path::Path;

use super::facts::{MAIN_BRANCHES, RepoFacts, main_lines};
use super::git::{MAX_LISTING, MAX_NAMES, MergedPr, Repo, merged_pulls, run};
use super::porcelain;
use crate::git::Gh;
use crate::git::MAX_SHORT;
use crate::git::{Id, trim_line};

/// The most bytes of a branch's reflog read.
const MAX_REFLOG: usize = 1024 * 1024;

/// Whether a branch is merged, and how that was found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Merged {
    /// Its tip is in this remote branch, such as `origin/main`.
    Ancestor(String),
    /// This merged pull request merged its tip.
    PullRequest(Box<MergedPr>),
    /// Not merged, or not known to be, and why.
    No(String),
}

impl Merged {
    pub fn is_merged(&self) -> bool {
        !matches!(self, Self::No(_))
    }

    /// How it was found, for a person.
    pub fn how(&self) -> String {
        match self {
            Self::Ancestor(remote) => format!("merged (in {remote})"),
            Self::PullRequest(pull) => format!("merged (pull request #{})", pull.number),
            Self::No(why) => why.clone(),
        }
    }
}

/// What ancestry alone says of a branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Local {
    /// That is the answer.
    Done(Merged),
    /// Only a merged pull request can tell, and `gh` is there to ask.
    AskGh,
}

/// Whether `branch`, whose tip is the commit `tip`, is merged in `repo`, asking `gh` when it
/// is given and ancestry is not enough.
pub fn merged(repo: &Repo, gh: Option<&Gh>, facts: &RepoFacts, branch: &str, tip: &str) -> Merged {
    match locally(repo, facts, branch, tip, gh.is_some()) {
        Local::Done(merged) => merged,
        Local::AskGh => match gh {
            Some(gh) => by_pull_request(repo, gh, facts, branch, tip),
            None => Merged::No("not known: gh is not found".to_owned()),
        },
    }
}

/// What ancestry says of `branch`, whose tip is `tip`, with no `gh`: the answer, or that a pull
/// request must be asked about, when `have_gh` says `gh` is there.
pub fn locally(repo: &Repo, facts: &RepoFacts, branch: &str, tip: &str, have_gh: bool) -> Local {
    let no = |why: &str| Local::Done(Merged::No(why.to_owned()));
    if facts.remotes.is_empty() {
        return no("not merged: the repository has no remote");
    }
    let mains = match &facts.mains {
        Ok(mains) => mains,
        Err(why) => return Local::Done(Merged::No(format!("not known: {why}"))),
    };
    if made_a_commit(repo, branch)
        && let Some(remote) = containing(repo, tip, mains)
    {
        return Local::Done(Merged::Ancestor(remote));
    }
    if !facts.pushed.contains(branch) {
        return no("not merged: never pushed");
    }
    if facts.github.is_none() {
        return no("not merged, as far as the remotes show");
    }
    if !have_gh {
        return no("not merged, as far as the remotes show; gh is not found");
    }
    Local::AskGh
}

/// Whether the work of a session at `dir`, a worktree of `repo`, is merged, at a turn's end
/// (ADR 0121, "Merged work is not ready for review, as amended"). `tree` is the tree of
/// everything there git does not ignore, as the session's review snapshot took it. It must be
/// the tree of the commit checked out, so nothing is uncommitted, staged or untracked; a branch
/// must be checked out; and ancestry alone must find that branch merged, as [`locally`] does:
/// a commit made on it, and its tip in a remote's main line. `gh` is never asked here: a
/// listing or a removal asks it. The cheap refusals come first, and only the main lines are
/// read of the remotes, as nothing else can change an answer without `gh`.
pub fn work_merged(repo: &Repo, dir: &Path, tree: &Id) -> Merged {
    let no = |why: &str| Merged::No(why.to_owned());
    let listed = match repo.worktrees() {
        Ok(listed) => listed,
        Err(why) => return Merged::No(format!("not known: {why}")),
    };
    let Some(here) = listed
        .into_iter()
        .find(|w| oso_core::project::same_place(&w.path, dir))
    else {
        return no("not known: it is not a worktree of this repository");
    };
    let (Some(branch), Some(head)) = (here.branch, here.head) else {
        return no("not merged: no branch is checked out");
    };
    if Id::parse(head.as_bytes()).is_none() || committed_tree(repo, &head).as_ref() != Some(tree) {
        return no("not merged: work is not committed");
    }
    if !made_a_commit(repo, &branch) {
        return no("not merged: no commit of its own");
    }
    let remotes = repo.remotes();
    if remotes.is_empty() {
        return no("not merged: the repository has no remote");
    }
    let mut mains = match main_lines(repo) {
        Ok(mains) => mains,
        Err(why) => return Merged::No(format!("not known: {why}")),
    };
    // Only a configured remote's main line, and never the branch's own copy that a remote's
    // `HEAD` may point to.
    mains.retain(|name| {
        remotes.iter().any(|remote| {
            name.strip_prefix(&format!("refs/remotes/{remote}/"))
                .is_some_and(|line| line != branch)
        })
    });
    containing(repo, &head, &mains).map_or_else(
        || no("not merged, as far as the remotes show"),
        Merged::Ancestor,
    )
}

/// What `branch`, whose tip is `tip`, holds that no remote's main line does, after its name, for
/// the question of a removal that takes its worktree unmerged (ADR 0220): "has 3 commits not
/// merged into "origin/main"", "has no commits of its own" when it has none such, or "is " and
/// `why`, check 5's words, when no main line can be counted against. A merge `gh` could not be
/// asked about is added, as a squash merge holds none of the commits. Only a count says "no
/// commits": a reflog can be empty, or gone, on a branch that holds work. The main line's name
/// is quoted, and a reason that is not plain ASCII is not given, as both come from refs and
/// error text that any process writing the repository can shape.
pub fn unmerged_words(
    repo: &Repo,
    facts: &RepoFacts,
    branch: &str,
    tip: &str,
    why: &str,
) -> String {
    let why = if why.bytes().all(|b| b == b' ' || b.is_ascii_graphic()) {
        why
    } else {
        "not known to be merged"
    };
    let Some(main) = first_main(facts, branch) else {
        return format!("is {why}");
    };
    let range = format!("{main}..{tip}");
    let args = ["rev-list", "--count", "--end-of-options", &range, "--"];
    let count = run(repo.git(), &args, MAX_SHORT)
        .ok()
        .and_then(|out| String::from_utf8(out).ok())
        .and_then(|out| out.trim().parse::<u64>().ok());
    let Some(count) = count else {
        return format!("is {why}");
    };
    if count == 0 {
        return "has no commits of its own".to_owned();
    }
    let line = crate::sessions::tools::quoted(main.trim_start_matches("refs/remotes/"));
    let commits = if count == 1 { "commit" } else { "commits" };
    let mut words = format!("has {count} {commits} not merged into {line}");
    if why.starts_with("not known") {
        words.push_str(&format!(" ({why})"));
    }
    words
}

/// The main line a branch not merged is counted against: the first remote's, `origin` first,
/// then by name, and never the branch's own copy that a remote's `HEAD` may point to.
fn first_main(facts: &RepoFacts, branch: &str) -> Option<String> {
    let mains = facts.mains.as_ref().ok()?;
    facts.remotes.iter().find_map(|remote| {
        let prefix = format!("refs/remotes/{remote}/");
        let mut lines: Vec<&String> = (mains.iter())
            .filter(|name| {
                name.strip_prefix(&prefix)
                    .is_some_and(|line| line != branch)
            })
            .collect();
        lines.sort_by_key(|name| {
            let line = &name[prefix.len()..];
            let rank = MAIN_BRANCHES.iter().position(|main| *main == line);
            (rank.unwrap_or(MAIN_BRANCHES.len()), line.to_owned())
        });
        lines.first().map(|name| (*name).clone())
    })
}

/// The tree of the commit `commit`, by its full name.
fn committed_tree(repo: &Repo, commit: &str) -> Option<Id> {
    let tree = format!("{commit}^{{tree}}");
    let args = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &tree,
    ];
    let out = run(repo.git(), &args, MAX_SHORT).ok()?;
    Id::parse(trim_line(&out))
}

/// Whether the branch's reflog shows a commit made on it.
fn made_a_commit(repo: &Repo, branch: &str) -> bool {
    let reference = format!("refs/heads/{branch}");
    let args = ["log", "-g", "--format=%gs", "-z", &reference, "--"];
    repo.run(&args, MAX_REFLOG)
        .is_ok_and(|reflog| porcelain::made_a_commit(&reflog))
}

/// The first main line, by its short name, that holds `tip`: git looks only at the refs in
/// `mains`, each named in full.
fn containing(repo: &Repo, tip: &str, mains: &HashSet<String>) -> Option<String> {
    if mains.is_empty() {
        return None;
    }
    let mut patterns: Vec<&str> = mains.iter().map(String::as_str).collect();
    patterns.sort_unstable();
    let contains = format!("--contains={tip}");
    let mut args = vec!["for-each-ref", &contains, "--format=%(refname)%00"];
    args.extend(patterns);
    let out = repo.run(&args, MAX_LISTING).ok()?;
    let mut found: Vec<String> = porcelain::names(&out, MAX_NAMES)
        .into_iter()
        .filter(|name| mains.contains(name))
        .collect();
    found.sort();
    found
        .into_iter()
        .next()
        .map(|name| name.trim_start_matches("refs/remotes/").to_owned())
}

/// Whether `gh` knows of a merged pull request that merged `tip`, for the GitHub repository
/// of `facts`.
pub fn by_pull_request(repo: &Repo, gh: &Gh, facts: &RepoFacts, branch: &str, tip: &str) -> Merged {
    let Some((remote, github)) = &facts.github else {
        return Merged::No("not merged, as far as the remotes show".to_owned());
    };
    let bases: HashSet<String> = facts
        .mains
        .iter()
        .flatten()
        .filter_map(|name| name.strip_prefix(&format!("refs/remotes/{remote}/")))
        .map(str::to_owned)
        .chain(MAIN_BRANCHES.map(str::to_owned))
        .collect();
    let pulls = match merged_pulls(gh, github, branch, repo.hooks()) {
        Ok(pulls) => pulls,
        Err(why) => return Merged::No(format!("not known: {why}")),
    };
    pulls
        .iter()
        .filter(|pull| bases.contains(&pull.base))
        .find(|pull| pull.head == tip || leads_to(repo, tip, &pull.head))
        .map_or_else(
            || Merged::No("not merged: no merged pull request holds its tip".to_owned()),
            |pull| Merged::PullRequest(Box::new(pull.clone())),
        )
}

/// Whether `tip` is an ancestor of `head`, a commit this repository has.
fn leads_to(repo: &Repo, tip: &str, head: &str) -> bool {
    if !head.bytes().all(|b| b.is_ascii_hexdigit()) || head.len() < 40 {
        return false;
    }
    repo.git().is_ancestor(tip, head).unwrap_or(false)
}

/// The commit a branch's tip is, by its full name.
pub fn tip(repo: &Repo, branch: &str) -> Option<String> {
    let reference = format!("refs/heads/{branch}^{{commit}}");
    let args = [
        "rev-parse",
        "--verify",
        "--quiet",
        "--end-of-options",
        &reference,
    ];
    let out = run(repo.git(), &args, MAX_SHORT).ok()?;
    let id = String::from_utf8(out).ok()?;
    let id = id.trim();
    id.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| id.to_owned())
        .filter(|id| !id.is_empty())
}
