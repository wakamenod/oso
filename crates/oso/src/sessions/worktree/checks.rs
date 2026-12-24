//! What is known of one linked worktree, and the five checks `worktree-remove` runs before it
//! removes one, in ADR 0121's order: a linked worktree of this repository; nothing uncommitted
//! or untracked; no unsaved buffer or unsent brief; no busy session; its branch merged. A
//! worktree whose removal runs is refused before them all (`Check::Removing`).
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; [`look`] runs on a
//! worktree job's thread, and what only the UI thread knows (buffers, hosted sessions) comes
//! with the job as [`Held`].
//!
//! The fifth no longer refuses by itself (ADR 0220): once the first four hold, a branch not
//! known to be merged is [`Removal::Unmerged`], which only the person's `y` removes. No branch
//! checked out, or a tip that cannot be read, still refuses: the branch is what keeps the work.
//!
//! A check that cannot be run refuses: a worktree is removed only when every check holds.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use super::facts::RepoFacts;
use super::forecast::Forecast;
use super::foreign;
use super::git::{MAX_LISTING, Repo, run, said};
use super::leftovers::Leftovers;
use super::merged::{self, Local, Merged};
use super::porcelain::{self, Status};
use crate::git::ListedWorktree;
use crate::git::{Gh, Git, GitError};

/// The most names of ignored files and directories kept, for the removal's question.
pub const MAX_IGNORED: usize = 1_000;

/// What the UI thread holds about a worktree when a job is asked for: its own state, which
/// the job cannot read.
#[derive(Clone, Debug, Default)]
pub struct Held {
    /// How many oso buffers under it have unsaved changes.
    pub unsaved: usize,
    /// Whether a `*Brief*` for it is not sent yet.
    pub unsent: bool,
    /// The hosted sessions in it that count as busy (see [`busy`]), by name.
    pub busy: Vec<String>,
    /// The hosted sessions in it settled on screen that count as busy only as a shell each
    /// runs in the background still runs, which Claude Code's registry calls `shell`, by name.
    pub shell: Vec<String>,
    /// The hosted sessions in it, not busy, whose state is ready for review, by name: a removal
    /// of it unmerged names them in its question (ADR 0220).
    pub review: Vec<String>,
    /// The sessions in it of drivers this oso does not know, each by its driver's name, if it
    /// may be said (ADR 0341, step 4): whether they run cannot be told.
    pub foreign: Vec<Option<String>>,
}

/// A hosted session that runs, as the UI thread sees it when a job is asked for. A failed or
/// stopped session is never busy, so none is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostedSession {
    pub directory: PathBuf,
    pub name: String,
    /// Its `claude`'s process id, while it runs.
    pub pid: Option<u32>,
    /// The state its screen gives is idle, done or ready for review. A session ready for
    /// review in a worktree checks 2 and 5 let go has its work committed and merged; one whose
    /// branch is not merged is named in the person's question (ADR 0220).
    pub settled: bool,
    /// Its state is ready for review: a removal that takes its worktree unmerged names it in
    /// the person's question (ADR 0220).
    pub review: bool,
    /// Its state may be old: its terminal is scrolled back and its live screen could not be
    /// read (ADR 0121, Q6 as amended).
    pub stale_screen: bool,
}

impl HostedSession {
    /// Its name as check 4's refusal gives it, saying why a stale one's state may be old.
    pub fn shown(&self) -> String {
        if self.stale_screen {
            format!("{} ({})", self.name, crate::sessions::screen::UNREAD)
        } else {
            self.name.clone()
        }
    }
}

/// Whether a hosted session that runs is busy, for check 4 (the author's choice, ADR 0121):
/// unless its screen's state is idle, done or ready for review *and* Claude Code's registry
/// says `idle` for its process (`registry_idle`). Each half alone can miss a turn or a
/// background task. Ready for review is settled because check 2 refuses its work unless it is
/// committed, and check 5 lets it go only merged ("Merged work is not ready for review, as
/// amended") or after the person's `y` to a question that names it (ADR 0220). A session
/// whose screen could not be read is busy whatever its last state, as a check that cannot be
/// run refuses ("A scrolled-back terminal's state, as amended").
pub fn busy(session: &HostedSession, registry_idle: bool) -> bool {
    !(session.settled && !session.stale_screen && registry_idle)
}

/// A check that does not hold, by its number in ADR 0121's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Check {
    /// A check that could not be run, and why: it refuses as a failed one does.
    Unknown(String),
    /// 1: not a linked worktree of this repository, or one git cannot remove now.
    NotLinked(String),
    /// A removal of it runs already.
    Removing,
    /// 2: changes not committed.
    Dirty(Status),
    /// 3: oso buffers under it with unsaved changes.
    Unsaved(usize),
    /// 3: a brief for it not sent.
    Unsent,
    /// 4: these hosted sessions in it are busy.
    Busy(Vec<String>),
    /// 4: these hosted sessions in it are settled, but each still runs a background shell.
    Shell(Vec<String>),
    /// 4: it holds sessions of drivers this oso does not know, by their drivers' names.
    Foreign(Vec<Option<String>>),
    /// 4: these sessions oso did not start run in it.
    External(Vec<String>),
    /// 5: it has no branch whose tip could be read, so its branch is not known to be merged,
    /// and why: a branch not known to be merged is [`Removal::Unmerged`] instead.
    NotMerged(String),
}

impl Check {
    /// Why removing it is refused, for a person.
    pub fn why(&self) -> String {
        match self {
            Self::Unknown(why) | Self::NotLinked(why) => why.clone(),
            Self::Removing => "a removal of it still runs".to_owned(),
            Self::Dirty(Status { changed, untracked }) => {
                format!("{changed} changed and {untracked} untracked files are not committed")
            }
            Self::Unsaved(1) => "a buffer in it has unsaved changes".to_owned(),
            Self::Unsaved(n) => format!("{n} buffers in it have unsaved changes"),
            Self::Unsent => "a brief for it is not sent".to_owned(),
            Self::Busy(names) => format!("session {} in it is busy", names.join(", ")),
            Self::Shell(names) => format!(
                "session {} in it still runs a background shell (Claude Code's registry says shell)",
                names.join(", ")
            ),
            Self::Foreign(drivers) => foreign::why(drivers),
            Self::External(names) => {
                format!(
                    "a session oso did not start runs in it: {}",
                    names.join(", ")
                )
            }
            Self::NotMerged(why) => format!("its branch is {why}"),
        }
    }
}

/// What is known of one linked worktree.
#[derive(Clone, Debug)]
pub struct Looked {
    pub listed: ListedWorktree,
    /// Check 1, from git's words alone: `Err` with why it cannot be removed.
    pub linked: Result<(), String>,
    /// Its changes, if they could be read.
    pub status: Option<Status>,
    /// Its branch's merge, once asked.
    pub merged: Option<Merged>,
    /// The tip of its branch, once its merge was asked and the tip read.
    pub tip: Option<String>,
    /// What its branch holds that no main line does, for a removal's question when it is not
    /// merged (see [`merged::unmerged_words`]); a listing does not read it.
    pub ahead: Option<String>,
    /// What git ignores in it, which a removal deletes: directories end with `/`.
    pub ignored: Vec<PathBuf>,
    /// What it holds on this machine only besides its files (ADR 0275, section 3), once a
    /// listing read it; a removal does not.
    pub leftovers: Option<Leftovers>,
    /// Sessions oso did not start that run in it, by name or process id.
    pub external: Vec<String>,
    /// Why Claude Code's registry could not be read in full, or could not place a session, if
    /// so: check 4 cannot tell whether a session oso did not start runs in it.
    pub registry_untold: Option<&'static str>,
    /// The hosted sessions in it that were busy when the job looked, by name: the registry's
    /// half of check 4, which only the job reads.
    pub busy: Vec<String>,
    /// Those of them settled on screen whose registry entry says a background shell runs.
    pub shell: Vec<String>,
    /// The tip of its branch, when only a merged pull request can tell whether it is merged
    /// and a row's look left `gh` to be asked after every row.
    pub gh_pending: Option<String>,
    /// A removal of it ran when the job looked.
    pub removing: bool,
    /// Whether its branch would merge into its landing branch cleanly, once a listing
    /// forecast it (ADR 0287).
    pub forecast: Option<Forecast>,
    /// When the job began to read its changes.
    pub looked_at: Instant,
}

impl Looked {
    /// Whether its changes were read and none is uncommitted or untracked: check 2 holds.
    pub fn clean(&self) -> bool {
        self.status
            .is_some_and(|status| status.changed == 0 && status.untracked == 0)
    }

    /// Whether it is clean and its branch is known to be merged: what a session in it changed
    /// needs no review (ADR 0121, "Merged work is not ready for review, as amended").
    pub fn work_merged(&self) -> bool {
        self.clean() && self.merged.as_ref().is_some_and(Merged::is_merged)
    }

    /// Its branch, when it is checked out, its tip was read and it is not known to have
    /// landed: what a removal takes only after the person's `y` (ADR 0220, ADR 0275), with
    /// `review` the sessions ready for review in it.
    pub fn unmerged(&self, review: &[String]) -> Option<Unmerged> {
        let words = match &self.merged {
            Some(Merged::No(why)) => format!("is {why}"),
            Some(Merged::Integrated(integrated)) => integrated.question_words(),
            _ => return None,
        };
        Some(Unmerged {
            branch: self.listed.branch.clone()?,
            tip: self.tip.clone()?,
            words: self.ahead.clone().unwrap_or(words),
            review: review.to_vec(),
        })
    }
}

/// A branch not known to have landed, merged into an integration branch or not, whose worktree
/// a removal takes only after the person's `y` (ADR 0220, ADR 0275). The branch is kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unmerged {
    pub branch: String,
    /// Its tip when the question was asked: a removal after the `y` refuses another.
    pub tip: String,
    /// What it holds that no main line does, after its name: "has 3 commits not merged into
    /// origin/main", "has no commits of its own", "is merged into "origin/develop" but not yet
    /// in "origin/main"", or why it is not known to be merged.
    pub words: String,
    /// The sessions in its worktree ready for review, by name, which the removal stops and
    /// archives.
    pub review: Vec<String>,
}

impl Unmerged {
    /// What the question says of it, starting with a capital: its branch's commits, then the
    /// sessions ready for review that the removal stops. Names are quoted, as an agent may
    /// have chosen them.
    pub fn said(&self) -> String {
        let quoted = crate::sessions::tools::quoted;
        let mut said = format!("Branch {} {}", quoted(&self.branch), self.words);
        let names: Vec<String> = (self.review.iter())
            .take(MAX_NAMED)
            .map(|name| quoted(name))
            .collect();
        let more = self.review.len().saturating_sub(MAX_NAMED);
        let named = match more {
            0 => names.join(", "),
            more => format!("{} and {more} more", names.join(", ")),
        };
        // What `y` does comes before the names, which a cut question may lose.
        match self.review.len() {
            0 => {}
            1 => said.push_str(&format!(
                "; it stops and archives the session ready for review in it, {named}"
            )),
            n => said.push_str(&format!(
                "; it stops and archives the {n} sessions ready for review in it, {named}"
            )),
        }
        said
    }

    /// Whether a removal may take `now`, found by its checks after the person's `y` to `self`:
    /// the same branch at the same tip, and no session ready for review that the question did
    /// not name. Why not, if not.
    ///
    /// # Errors
    ///
    /// What changed since the question.
    pub fn still(&self, now: &Unmerged) -> Result<(), String> {
        if now.branch != self.branch || now.tip != self.tip {
            return Err("its branch changed since the question: run worktree-remove again".into());
        }
        if now.review.iter().any(|name| !self.review.contains(name)) {
            return Err(
                "a session in it became ready for review since the question: run \
                        worktree-remove again"
                    .into(),
            );
        }
        Ok(())
    }
}

/// The most sessions ready for review a question names.
const MAX_NAMED: usize = 5;

/// What a removal takes once no check refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removal {
    /// Its branch landed (ADR 0275): no question is about it.
    Merged,
    /// Its branch is not known to have landed: only the person's `y` removes it (ADR 0220).
    Unmerged(Unmerged),
}

/// How far [`look`] goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Depth {
    /// Every fact, and no `gh`, for a row of `worktree-list`: `gh` is asked after every row,
    /// as [`Looked::gh_pending`] says.
    Local,
    /// In ADR 0121's order, stopping at the first check that fails, for a removal.
    UntilRefused,
    /// As [`Depth::UntilRefused`], but uncommitted and untracked files do not refuse (check
    /// 2): an orchestrator's removal the person's configuration lets go unasked saves them as a
    /// patch first (ADR 0331).
    Saving,
}

impl Depth {
    /// Whether it stops at the first check that fails: a removal's.
    fn until_refused(self) -> bool {
        self != Depth::Local
    }

    /// Whether uncommitted and untracked files let the removal go on, as it saves them.
    fn saves(self) -> bool {
        self == Depth::Saving
    }
}

/// Looks at the linked worktree `listed` of `repo`, with what the job read of the repository
/// once, asking `gh` if ancestry is not enough and `depth` allows.
pub fn look(
    repo: &Repo,
    gh: Option<&Gh>,
    facts: &RepoFacts,
    listed: ListedWorktree,
    held: &Held,
    depth: Depth,
) -> Looked {
    let mut looked = Looked {
        looked_at: Instant::now(),
        linked: linked(repo, &listed),
        listed,
        status: None,
        merged: None,
        tip: None,
        ahead: None,
        ignored: Vec::new(),
        leftovers: None,
        external: Vec::new(),
        registry_untold: None,
        busy: held.busy.clone(),
        shell: held.shell.clone(),
        gh_pending: None,
        removing: false,
        forecast: None,
    };
    let git = repo.in_worktree(&looked.listed.path);
    let stop =
        |looked: &Looked| depth.until_refused() && first_at(looked, held, depth.saves()).is_some();
    if looked.linked.is_ok() && git.is_none() {
        looked.linked = Err("its .git does not name this repository back".to_owned());
    }
    // Check 1 first: what only the UI thread holds is checks 3 and 4, after check 2.
    if depth.until_refused() && looked.linked.is_err() {
        return looked;
    }
    if let Some(git) = &git {
        let args = ["status", "--porcelain", "-z", "--untracked-files=all"];
        looked.status = run(git, &args, MAX_LISTING)
            .ok()
            .map(|out| porcelain::status(&out));
        // What a removal deletes: named in its question, and among a row's leftovers.
        looked.ignored = ignored(git);
    }
    looked.external = facts.external_in(&looked.listed.path);
    looked.registry_untold = facts.registry_untold;
    if stop(&looked) {
        return looked;
    }
    let merged = match (&looked.listed.branch, &looked.listed.head) {
        (Some(branch), Some(_)) => match merged::tip(repo, branch) {
            Some(tip) if depth == Depth::Local => {
                let merged = match merged::locally(repo, facts, branch, &tip, gh.is_some()) {
                    Local::Done(merged) => merged,
                    Local::AskGh { meanwhile } => {
                        looked.gh_pending = Some(tip.clone());
                        meanwhile
                    }
                };
                looked.tip = Some(tip);
                merged
            }
            Some(tip) => {
                let merged = merged::merged(repo, gh, facts, branch, &tip)
                    .noted(facts.fetch_failed.as_deref());
                // What the person's question names of it.
                if let Merged::No(why) = &merged {
                    looked.ahead = Some(merged::unmerged_words(repo, facts, branch, &tip, why));
                }
                looked.tip = Some(tip);
                merged
            }
            None => Merged::No("not known: its tip cannot be read".to_owned()),
        },
        _ => Merged::No("not merged: no branch is checked out".to_owned()),
    };
    // A removal's judgment is noted where it is made, before its question's words.
    looked.merged = Some(match depth {
        Depth::Local => merged.noted(facts.fetch_failed.as_deref()),
        Depth::UntilRefused | Depth::Saving => merged,
    });
    looked
}

/// What git ignores in the worktree `git` runs in, which a removal deletes.
fn ignored(git: &Git) -> Vec<PathBuf> {
    let args = [
        "ls-files",
        "-z",
        "--others",
        "--ignored",
        "--exclude-standard",
        "--directory",
    ];
    run(git, &args, MAX_LISTING)
        .map(|out| porcelain::paths(&out, MAX_IGNORED))
        .unwrap_or_default()
}

/// Check 1 from git's listing: a linked worktree, not the main one, not bare, locked or
/// prunable, whose directory is there.
fn linked(repo: &Repo, listed: &ListedWorktree) -> Result<(), String> {
    if listed.bare || oso_core::project::same_place(&listed.path, repo.main()) {
        return Err("it is the repository's main worktree".to_owned());
    }
    if listed.locked {
        return Err("it is locked (git worktree unlock)".to_owned());
    }
    if listed.prunable || !listed.path.is_dir() {
        return Err("its directory is gone (git worktree prune clears it)".to_owned());
    }
    Ok(())
}

/// The first check that does not hold, in ADR 0121's order, from what is known so far: a fact
/// not looked at yet does not refuse here, so a removal asks for every fact first.
pub fn first(looked: &Looked, held: &Held) -> Option<Check> {
    first_at(looked, held, false)
}

/// [`first`], where uncommitted and untracked files do not refuse if `saves`: the removal saves
/// them as a patch first (ADR 0331).
fn first_at(looked: &Looked, held: &Held, saves: bool) -> Option<Check> {
    if looked.removing {
        return Some(Check::Removing);
    }
    if let Err(why) = &looked.linked {
        return Some(Check::NotLinked(why.clone()));
    }
    if let Some(status) = looked.status
        && (status.changed > 0 || status.untracked > 0)
        && !saves
    {
        return Some(Check::Dirty(status));
    }
    // 4 cannot be run on a registry not read in full. Its refusal comes before a busy
    // session's, as an entry not read leaves a settled session busy too.
    if let Some(why) = looked.registry_untold
        && held.unsaved == 0
        && !held.unsent
    {
        return Some(Check::Unknown(why.to_owned()));
    }
    if let Some(check) = held_refusal(held) {
        return Some(check);
    }
    if !looked.busy.is_empty() {
        return Some(Check::Busy(looked.busy.clone()));
    }
    if !looked.shell.is_empty() {
        return Some(Check::Shell(looked.shell.clone()));
    }
    if !looked.external.is_empty() {
        return Some(Check::External(looked.external.clone()));
    }
    // A branch not known to be merged asks the person instead (ADR 0220).
    match &looked.merged {
        Some(Merged::No(why)) if looked.unmerged(&[]).is_none() => {
            Some(Check::NotMerged(why.clone()))
        }
        _ => None,
    }
}

/// The first of checks 3 and 4 that what the UI thread holds fails: unsaved buffers, an unsent
/// brief, busy sessions, sessions of drivers this oso does not know.
pub fn held_refusal(held: &Held) -> Option<Check> {
    if held.unsaved > 0 {
        return Some(Check::Unsaved(held.unsaved));
    }
    if held.unsent {
        return Some(Check::Unsent);
    }
    if !held.busy.is_empty() {
        return Some(Check::Busy(held.busy.clone()));
    }
    if !held.shell.is_empty() {
        return Some(Check::Shell(held.shell.clone()));
    }
    (!held.foreign.is_empty()).then(|| Check::Foreign(held.foreign.clone()))
}

/// Whether every check holds: each fact was read, and none refuses. A branch not known to have
/// landed is [`Removal::Unmerged`], naming the sessions ready for review that `held` holds.
pub fn removable(looked: &Looked, held: &Held) -> Result<Removal, Check> {
    removable_at(looked, held, Depth::UntilRefused)
}

/// [`removable`], at `depth`: a [`Depth::Saving`] removal takes uncommitted and untracked
/// files, which it saves first (ADR 0331).
///
/// # Errors
///
/// The first check that does not hold.
pub fn removable_at(looked: &Looked, held: &Held, depth: Depth) -> Result<Removal, Check> {
    if let Some(check) = first_at(looked, held, depth.saves()) {
        return Err(check);
    }
    if looked.status.is_none() {
        return Err(Check::Unknown(
            "its changes cannot be read, so it is not known to be clean".to_owned(),
        ));
    }
    if looked.merged.as_ref().is_some_and(Merged::is_landed) {
        return Ok(Removal::Merged);
    }
    looked
        .unmerged(&held.review)
        .map(Removal::Unmerged)
        .ok_or_else(|| Check::NotMerged("not known to be merged".to_owned()))
}

/// Removes the linked worktree at `path` with `git worktree remove`, without `--force` unless
/// `force`: git itself then refuses one that has changes by then. Only a removal that saved
/// the worktree's uncommitted and untracked files as a patch just before passes `force` (ADR
/// 0331); one `--force` still refuses a locked worktree, which check 1 refuses first anyway.
/// Its branch is kept.
///
/// git runs with no time limit, in a session of its own with no controlling terminal, so a
/// filter that opens the terminal fails instead of stopping. Once it runs, every check has held
/// and it may be deleting, and a kill would leave the worktree half removed, which check 2 then
/// refuses: only `stop`, set by the person's `worktree-remove-stop` after a warning, stops it.
/// Deleting a large ignored `target/` can take longer than the 10 s of every other run (ADR
/// 0121, "Worktree removal, as fixed"). Quitting oso leaves it to finish.
///
/// # Errors
///
/// What git said.
pub fn remove(repo: &Repo, path: &Path, stop: &AtomicBool, force: bool) -> Result<(), String> {
    let Some(path) = path.to_str() else {
        return Err("its path is not UTF-8".to_owned());
    };
    let args: &[&str] = if force {
        &["worktree", "remove", "--force", "--", path]
    } else {
        &["worktree", "remove", "--", path]
    };
    let args: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
    let git = repo.git().detached();
    let out = (git.run_long(&args, &[], None, stop)).map_err(|e| said(&e))?;
    if out.status.success() {
        return Ok(());
    }
    Err(said(&GitError::Failed {
        status: out.status.code(),
        stderr: out.stderr,
    }))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{HostedSession, busy};

    fn session(settled: bool) -> HostedSession {
        HostedSession {
            directory: PathBuf::from("/r/.claude/worktrees/a"),
            name: "a".to_owned(),
            pid: Some(42),
            settled,
            review: false,
            stale_screen: false,
        }
    }

    /// A clean linked worktree, its merge not asked yet, with nothing else in it.
    fn looked() -> super::Looked {
        use super::super::porcelain::Status;
        use crate::git::ListedWorktree;
        super::Looked {
            listed: ListedWorktree {
                path: PathBuf::from("/r/.claude/worktrees/a"),
                head: None,
                branch: Some("a".to_owned()),
                bare: false,
                detached: false,
                locked: false,
                prunable: false,
            },
            linked: Ok(()),
            status: Some(Status::default()),
            merged: None,
            tip: None,
            ahead: None,
            ignored: Vec::new(),
            leftovers: None,
            external: Vec::new(),
            registry_untold: None,
            busy: Vec::new(),
            shell: Vec::new(),
            gh_pending: None,
            removing: false,
            forecast: None,
            looked_at: std::time::Instant::now(),
        }
    }

    #[test]
    fn a_clean_merged_worktree_is_its_sessions_work_merged() {
        use super::super::merged::Merged;
        use super::super::porcelain::Status;
        let mut looked = looked();
        looked.merged = Some(Merged::Ancestor("origin/main".to_owned()));
        assert!(looked.work_merged());
        looked.status = Some(Status {
            changed: 0,
            untracked: 1,
        });
        assert!(
            !looked.work_merged(),
            "an untracked file is work not merged"
        );
        looked.status = None;
        assert!(!looked.work_merged(), "changes not read");
        looked.status = Some(Status::default());
        looked.merged = Some(Merged::No("not merged: never pushed".to_owned()));
        assert!(!looked.work_merged());
        looked.merged = None;
        assert!(!looked.work_merged(), "not asked yet");
    }

    #[test]
    fn a_registry_not_listed_in_full_refuses_after_check_3_and_before_busy() {
        use super::super::merged::Merged;
        use super::{Check, Held, Removal, removable};
        let mut looked = looked();
        looked.merged = Some(Merged::Ancestor("origin/main".to_owned()));
        assert_eq!(removable(&looked, &Held::default()), Ok(Removal::Merged));
        looked.registry_untold = Some("not listed");
        let unknown = Err(Check::Unknown("not listed".to_owned()));
        assert_eq!(removable(&looked, &Held::default()), unknown);
        let busy = Held {
            busy: vec!["a".to_owned()],
            ..Held::default()
        };
        assert_eq!(removable(&looked, &busy), unknown);
        looked.busy = vec!["a".to_owned()];
        looked.external = vec!["b".to_owned()];
        assert_eq!(removable(&looked, &Held::default()), unknown);
        let unsaved = Held {
            unsaved: 1,
            ..Held::default()
        };
        assert_eq!(removable(&looked, &unsaved), Err(Check::Unsaved(1)));
    }

    #[test]
    fn a_branch_not_merged_is_said_with_the_sessions_its_removal_stops() {
        use super::Unmerged;
        let mut unmerged = Unmerged {
            branch: "fix\"x".to_owned(),
            tip: "a".repeat(40),
            words: "has 2 commits not merged into origin/main".to_owned(),
            review: Vec::new(),
        };
        assert_eq!(
            unmerged.said(),
            "Branch \"fix\\\"x\" has 2 commits not merged into origin/main"
        );
        unmerged.review = vec!["one".to_owned()];
        assert!(
            unmerged
                .said()
                .ends_with("; it stops and archives the session ready for review in it, \"one\"")
        );
        unmerged.review = (0..7).map(|n| format!("s{n}")).collect();
        let said = unmerged.said();
        assert!(
            said.contains("the 7 sessions ready for review in it, \"s0\"")
                && said.ends_with("\"s4\" and 2 more"),
            "{said}"
        );
    }

    #[test]
    fn a_removal_after_the_question_takes_only_what_it_named() {
        use super::Unmerged;
        let asked = Unmerged {
            branch: "b".to_owned(),
            tip: "a".repeat(40),
            words: "has no commits of its own".to_owned(),
            review: vec!["one".to_owned()],
        };
        assert_eq!(asked.still(&asked), Ok(()));
        let fewer = Unmerged {
            review: Vec::new(),
            ..asked.clone()
        };
        assert_eq!(asked.still(&fewer), Ok(()), "a session stopped meanwhile");
        let more = Unmerged {
            review: vec!["one".to_owned(), "two".to_owned()],
            ..asked.clone()
        };
        assert!(asked.still(&more).is_err());
        let moved = Unmerged {
            tip: "b".repeat(40),
            ..asked.clone()
        };
        assert!(asked.still(&moved).is_err());
        let other = Unmerged {
            branch: "c".to_owned(),
            ..asked.clone()
        };
        assert!(asked.still(&other).is_err());
    }

    #[test]
    fn a_working_session_is_busy_whatever_the_registry_says() {
        assert!(busy(&session(false), true));
        assert!(busy(&session(false), false));
    }

    #[test]
    fn an_idle_screen_with_a_busy_registry_is_busy() {
        assert!(busy(&session(true), false));
    }

    #[test]
    fn idle_on_screen_and_in_the_registry_is_not_busy() {
        assert!(!busy(&session(true), true));
    }
}
