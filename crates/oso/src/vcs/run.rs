//! A repository's thread for git's long runs, `oso-vcs-run` (ADR 0127, step 1b): a commit with
//! the repository's hooks, which has no time limit, the message an amend starts from, and, from
//! step 1c, reading the record of what discards kept and writing a copy back; from step 2,
//! pushes, pulls and fetches (`remotes`), and planning where a push goes, and from ADR 0225
//! listing what a pull's `e` picks from; from step 3a,
//! continuing, skipping and aborting what is stopped (`sequence`); from step 3b, stashing
//! (`stash`) and branches (`branch`); from step 4b, a graph's tags, cherry-picks and reverts
//! (`graph`); from step 5a-2, making and merging pull requests, `gh`'s long runs (`pr`); from
//! step 3c, a local merge (`merge`) and tags (`tag`).
//!
//! Must not depend on: `app`, `dispatch`, winit or the UI thread; the caller hands requests in,
//! takes reports out, and supplies the wake-up.
//!
//! - It starts only from a [`TrustedRoot`], looks at the root before each request, and finds
//!   git as the status's thread does: the repository's top must be the root. A run stops once
//!   the root is revoked, as once the person stops it.
//! - A commit runs the repository's own hooks, with the environment `git`'s runner gives a
//!   hook and the names of `[git] pass_env`, in a process group of its own, so that a stop
//!   ends what a hook started too. No `GIT_LITERAL_PATHSPECS`: a hook's own git takes its
//!   paths as patterns.
//! - What git writes streams out as lines a log shows ([`commit::log_lines`]), sent at most
//!   every [`FLUSH`], at most [`MAX_FLUSH`] bytes at once, with a line that says how many were
//!   left out before them (`stream`). The time since it began is sent each second, and a
//!   remote's progress as it changes.
//! - A failure names the hooks that may have made it, from the hooks directory git says it
//!   uses (`core.hooksPath` respected).
//! - One request at a time; the UI refuses a second run while one is under way (ADR 0127,
//!   step 1b, Q8). Worktrees of one repository are projects of their own, each with its
//!   thread: a run takes its repository's slot first, which they share, and is refused while
//!   another worktree's run holds it (`slot`).
//! - What is at the index's lock is looked at as each request begins; a stop that left a lock,
//!   or a failure whose output names one that is there, is reported before the run's end, and
//!   a failure on the lock says so in place of a hook's name (ADR 0168). The lock is taken
//!   away only when asked, and only if it is still the file noted.

use std::cell::Cell;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use oso_core::editor::{CommitKind, CommitSwitches};

use super::branch::{BranchRead, BranchRun, Branches, DeletePlan};
use super::commit;
use super::discarded::{self, Entry};
use super::keep;
use super::lock::{self, Id, Lock, Noted, Seen};
use super::read::{find, hooks_dir};
use crate::git::{Ender, Git, TrustedRoot};

mod branch;
mod graph;
mod head;
mod merge;
mod pr;
mod remotes;
mod sequence;
mod slot;
mod stash;
mod stream;
mod tag;

pub(crate) use remotes::{Planned, RemoteRun, Source, Want};
pub(crate) use slot::Slots;
pub(crate) use stash::StashRun;
use stream::stream;

/// How often what a run wrote is sent on.
pub(crate) const FLUSH: Duration = Duration::from_millis(100);
/// The most bytes sent on at once: a log shows the end of a flood, and says how much of it
/// was left out, so that a hook that writes fast costs the UI thread little.
pub(crate) const MAX_FLUSH: usize = 256 * 1024;

/// What the thread is asked to do.
pub(crate) enum RunRequest {
    /// Read `HEAD`'s message, which amending and rewording start from.
    Message,
    /// Read the last subjects, which a draft request names (step 6a).
    Subjects,
    /// Read what discards in this repository kept (step 1c).
    Discarded,
    /// Write the copy `entry` back to its file; `secret` if a buffer of the file may hold
    /// secrets, which no copy is kept of.
    Restore { entry: Entry, secret: bool },
    /// Make the commit `kind` with `switches`, `message` on standard input if it takes one, and
    /// the names `pass` passes on to its hooks; a fixup or a squash for the commit `target`.
    /// Refused if `HEAD` moved from `head` since it was asked for ([`commit::moved`]).
    Commit {
        kind: CommitKind,
        switches: CommitSwitches,
        message: Option<Vec<u8>>,
        pass: Vec<String>,
        target: Option<String>,
        head: commit::Head,
    },
    /// A push's plan, or a push, a pull or a fetch (step 2).
    Remote(RemoteRun),
    /// Continue, skip or abort what is stopped, as `want` says, with the names `pass` passes on
    /// to the hooks (step 3a).
    Step {
        want: super::sequence::Want,
        pass: Vec<String>,
    },
    /// Push onto the stash, or apply, pop or drop a stash, as `run` says, with the names `pass`
    /// passes on to the hooks (step 3b).
    Stash { run: StashRun, pass: Vec<String> },
    /// List the branches, or plan a delete, as `read` says, with the plain git (step 3b).
    BranchRead(BranchRead),
    /// Check out, create, rename or delete a branch, as `run` says, with the names `pass`
    /// passes on to the hooks (step 3b).
    Branch { run: BranchRun, pass: Vec<String> },
    /// Make a tag, cherry-pick or revert from a graph, as `run` says, with the names `pass`
    /// passes on to the hooks (step 4b).
    Graph {
        run: super::graph::GraphRun,
        pass: Vec<String>,
    },
    /// List the tags or remotes, or plan a tag's act, as `read` says (step 3c).
    TagRead(super::tag::TagRead),
    /// Delete, push or delete from a remote the tag `run` planned, with the names `pass`
    /// passes on to the hooks (step 3c).
    Tag {
        run: super::tag::TagPlan,
        pass: Vec<String>,
    },
    /// Make or merge a pull request through `gh`, as `run` says (step 5a-2).
    Pr { run: super::pr::create::PrRun },
    /// Take away the index's lock if it is still the file `id`, as the person said `y`
    /// (ADR 0168).
    RemoveLock { id: Id },
}

/// How a run ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RunEnd {
    Done,
    /// It failed: what the echo area says, and the hooks that may have made it.
    Failed {
        said: String,
        hooks: Vec<&'static str>,
    },
    /// git ran but committed nothing, as `HEAD` moved while the hooks ran: what the echo area
    /// says. No hook is to blame, so no session is asked to fix it.
    Moved(String),
    /// It was asked to stop, and did.
    Stopped,
    /// It did not start: why.
    Refused(String),
}

/// What the thread found.
pub(crate) enum RunReport {
    /// `HEAD`'s message and where `HEAD` was as it was read, or why it could not be read.
    Message(Result<(String, commit::Head), String>),
    /// The last subjects, newest first, none if they could not be read; and the request's id,
    /// or why there is none.
    Subjects {
        subjects: Vec<String>,
        id: Result<String, String>,
    },
    /// What discards in this repository kept, newest first, or why it could not be read.
    Discarded(Result<Vec<Entry>, String>),
    /// Where a push goes, or why it goes nowhere (step 2); a pull's list is `Sources`.
    Planned(Result<Planned, String>),
    /// The remote branches a pull's `e` picks from, each `REMOTE/BRANCH`, or why there are
    /// none (ADR 0225).
    Sources(Result<Vec<String>, String>),
    /// The branches a branch's prompt lists, or why they could not be read (step 3b).
    Branches(Result<Branches, String>),
    /// Whether deleting `name` asks first, or why it is refused (step 3b).
    DeletePlanned {
        name: String,
        plan: Result<DeletePlan, String>,
    },
    /// A merge's plan for its question, or why it is refused (step 3c).
    MergePlanned(Result<super::merge::MergePlan, String>),
    /// What a tag's head asked the thread to read (step 3c).
    Tag(super::tag::TagReport),
    /// The progress a remote's run shows now, as `Writing objects 42%`.
    Progress(String),
    /// A copy was written back: what the echo area says, or why not.
    Restored(Result<String, String>),
    /// A run began: the command line the log shows.
    Began { line: String },
    /// What it wrote, as the log shows it.
    Output(String),
    /// Whole seconds since it began.
    Elapsed(u64),
    /// A stop left the index's lock, or a failure found one, as the run's end follows.
    Locked(Noted),
    /// The index's lock was taken away, or why not: what the echo area says, and whether the
    /// note stays, as the same file is still there.
    LockRemoved { said: String, kept: bool },
    /// It ended.
    Ended(RunEnd),
}

impl std::fmt::Debug for RunReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(_) => f.write_str("Message"),
            Self::Subjects { subjects, .. } => write!(f, "Subjects({})", subjects.len()),
            Self::Discarded(_) => f.write_str("Discarded"),
            Self::Planned(_) => f.write_str("Planned"),
            Self::Sources(_) => f.write_str("Sources"),
            Self::Branches(_) => f.write_str("Branches"),
            Self::DeletePlanned { .. } => f.write_str("DeletePlanned"),
            Self::MergePlanned(_) => f.write_str("MergePlanned"),
            Self::Tag(_) => f.write_str("Tag"),
            Self::Progress(_) => f.write_str("Progress"),
            Self::Restored(_) => f.write_str("Restored"),
            Self::Began { .. } => f.write_str("Began"),
            Self::Output(text) => write!(f, "Output({} bytes)", text.len()),
            Self::Elapsed(seconds) => write!(f, "Elapsed({seconds})"),
            Self::Locked(noted) => write!(f, "Locked(stopped: {})", noted.stopped),
            Self::LockRemoved { kept, .. } => write!(f, "LockRemoved(kept: {kept})"),
            Self::Ended(end) => write!(f, "Ended({end:?})"),
        }
    }
}

/// A repository's run thread. Dropping it stops a run under way.
pub(crate) struct Runner {
    requests: Sender<RunRequest>,
    stop: Arc<AtomicBool>,
    /// What ends the run under way, from the moment git starts: quitting reaches it before any
    /// report has.
    ender: Arc<Mutex<Option<Ender>>>,
}

/// What a run looks at as it goes: the stop the person asks for, the root's revocation, and
/// where its ender is put; and what it tells back: whether a failure's output named the
/// index's lock, which [`stream::stream_long`] sets, as every run streams.
struct Watch<'a> {
    stop: &'a AtomicBool,
    root: &'a TrustedRoot,
    ender: &'a Mutex<Option<Ender>>,
    named_lock: Cell<bool>,
    /// The repository's slot, which a run takes before git starts.
    slot: &'a slot::Slot,
}

impl Runner {
    /// Starts the thread for the project at `root`, with the hooks directory under `state` that
    /// the status's thread uses, handing each report to `send`, which says `false` once the
    /// event loop has gone; its runs take their repository's slot in `slots`.
    pub(crate) fn start(
        root: TrustedRoot,
        (state, slots): (Option<PathBuf>, Slots),
        send: impl FnMut(RunReport) -> bool + Send + 'static,
    ) -> std::io::Result<Runner> {
        let (requests, queue) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ender = Arc::new(Mutex::new(None));
        let (flag, slot) = (Arc::clone(&stop), Arc::clone(&ender));
        thread::Builder::new()
            .name("oso-vcs-run".into())
            .spawn(move || {
                let repository = slot::Slot::new(slots);
                let watch = Watch {
                    stop: &flag,
                    root: &root,
                    ender: &slot,
                    named_lock: Cell::new(false),
                    slot: &repository,
                };
                serve(&queue, send, &watch, state.as_deref());
            })?;
        Ok(Runner {
            requests,
            stop,
            ender,
        })
    }

    /// Sends the run under way's group `SIGTERM` at once, waiting for nothing: as oso ends.
    pub(crate) fn end(&self) {
        let ender = self.ender.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(ender) = ender.as_ref() {
            ender.end();
        }
    }

    /// Asks the thread for `request`; `false` if it has ended.
    pub(crate) fn ask(&self, request: RunRequest) -> bool {
        self.stop.store(false, Ordering::SeqCst);
        self.requests.send(request).is_ok()
    }

    /// Stops the run under way: `SIGTERM` to its group, `SIGKILL` after the grace.
    pub(crate) fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// git for the repository at `root`, found once and kept in `git`, while the root holds.
fn git_for(root: &TrustedRoot, state: Option<&Path>, git: &mut Option<Git>) -> Result<Git, String> {
    root.check()?;
    if let Some(git) = git {
        return Ok(Git::clone(git));
    }
    let hooks = hooks_dir(state)?;
    let found = find(root.path(), &hooks)?;
    *git = Some(found.clone());
    Ok(found)
}

fn serve(
    queue: &Receiver<RunRequest>,
    mut send: impl FnMut(RunReport) -> bool,
    watch: &Watch<'_>,
    state: Option<&Path>,
) {
    let root = watch.root;
    let mut git = None;
    let mut lock = None;
    while let Ok(request) = queue.recv() {
        let found = git_for(root, state, &mut git);
        // Where the lock is, asked of git until it says, as git is found.
        if lock.is_none() {
            lock = found.as_ref().ok().and_then(Lock::of);
        }
        let lock = found.as_ref().ok().and(lock.as_ref());
        let before = lock.and_then(Lock::look);
        watch.named_lock.set(false);
        let reports = answer(found, request, lock, watch, (state, &mut send));
        let reports = noted(reports, lock, before, watch);
        for report in reports {
            if !send(report) {
                return;
            }
        }
    }
}

/// What the thread reports of `request`, with git as `found` and the index's lock at `lock`;
/// what the run under way writes goes to `send` as it comes.
fn answer(
    found: Result<Git, String>,
    request: RunRequest,
    lock: Option<&Lock>,
    watch: &Watch<'_>,
    (state, mut send): (Option<&Path>, impl FnMut(RunReport) -> bool),
) -> Vec<RunReport> {
    let root = watch.root;
    match (found, request) {
        (Err(why), RunRequest::Message) => vec![RunReport::Message(Err(why))],
        (found, RunRequest::Subjects) => vec![RunReport::Subjects {
            subjects: found.map(|git| subjects(&git)).unwrap_or_default(),
            id: super::agent::request_id(),
        }],
        (Err(why), RunRequest::Discarded) => vec![RunReport::Discarded(Err(why))],
        (Err(why), RunRequest::Restore { .. }) => vec![RunReport::Restored(Err(why))],
        (Ok(_), RunRequest::Discarded) => vec![RunReport::Discarded(discards(root, state))],
        (Ok(git), RunRequest::Restore { entry, secret }) => {
            let done = keep::restore(&git, root, (&entry, secret), state, watch.stop);
            vec![RunReport::Restored(done)]
        }
        (found, RunRequest::Remote(run)) => vec![remotes::answer(found, run, watch, &mut send)],
        (found, RunRequest::BranchRead(read)) => vec![branch::read(found, read)],
        (found, RunRequest::TagRead(read)) => vec![tag::read(found, read, watch)],
        (Err(why), RunRequest::RemoveLock { .. }) => vec![RunReport::LockRemoved {
            said: format!("git: {why}"),
            kept: true,
        }],
        (Ok(_), RunRequest::RemoveLock { id }) => {
            let (said, kept) = lock.map_or_else(
                || {
                    (
                        "git does not say where the index's lock is".to_owned(),
                        true,
                    )
                },
                |lock| lock.remove(id),
            );
            vec![RunReport::LockRemoved { said, kept }]
        }
        // Every other run: it did not start.
        (Err(why), _) => vec![RunReport::Ended(RunEnd::Refused(why))],
        (Ok(git), RunRequest::Message) => vec![RunReport::Message(message(&git))],
        (Ok(git), request) => {
            let end = long_run(&git, request, (root, state), watch, &mut send);
            vec![ended(watch, end)]
        }
    }
}

/// How the long run `request`, a commit, a step, a stash's, a branch's, a tag's, a graph's or
/// a pull request's, ended, with git as `git`; what it writes goes to `send` as it comes.
fn long_run(
    git: &Git,
    request: RunRequest,
    (root, state): (&TrustedRoot, Option<&Path>),
    watch: &Watch<'_>,
    mut send: impl FnMut(RunReport) -> bool,
) -> RunEnd {
    // Held until the run ended, its own steps after git's too.
    let _claim = match watch.slot.claim(git) {
        Ok(claim) => claim,
        Err(why) => return RunEnd::Refused(why),
    };
    match request {
        RunRequest::Commit {
            kind,
            switches,
            message,
            pass,
            target,
            head,
        } => match head::check(git, kind, &head, target.as_deref()) {
            Ok(began) => Commit {
                git: git.with_own_hooks(&pass),
                kind,
                switches,
                message,
                target,
                began,
            }
            .run(watch, &mut send),
            Err(why) => RunEnd::Refused(why),
        },
        RunRequest::Step { want, pass } => sequence::step(git, &want, &pass, watch, &mut send),
        RunRequest::Stash { run, pass } => stash::run(git, &run, &pass, watch, &mut send),
        RunRequest::Branch { run, pass } => branch::run(git, &run, &pass, watch, &mut send),
        RunRequest::Tag { run, pass } => tag::run(git, &run, &pass, watch, &mut send),
        RunRequest::Graph { run, pass } => graph::run(git, &run, &pass, watch, &mut send),
        RunRequest::Pr { run } => pr::run(git, (root, state), &run, watch, &mut send),
        // `answer` answers these itself; each is named, so that a new request is placed.
        RunRequest::Message
        | RunRequest::Subjects
        | RunRequest::Discarded
        | RunRequest::Restore { .. }
        | RunRequest::Remote(_)
        | RunRequest::BranchRead(_)
        | RunRequest::TagRead(_)
        | RunRequest::RemoveLock { .. } => RunEnd::Refused("Not a run".to_owned()),
    }
}

/// What discards in the repository at `root` kept, newest first, from the record under
/// `state`.
fn discards(root: &TrustedRoot, state: Option<&Path>) -> Result<Vec<Entry>, String> {
    let root = root.path().as_os_str().as_encoded_bytes();
    state
        .ok_or_else(|| "oso has no state directory".to_owned())
        .and_then(|state| discarded::read(state).map_err(|e| e.to_string()))
        .map(|entries| discarded::of_root(entries, root))
}

/// `reports`, with what a run's end leaves at `lock`, `before` there as it began: a lock a stop
/// left, or one a failure names, said before the end, and the failure said as the lock's.
fn noted(
    mut reports: Vec<RunReport>,
    lock: Option<&Lock>,
    before: Option<Seen>,
    watch: &Watch<'_>,
) -> Vec<RunReport> {
    let Some(lock) = lock else {
        return reports;
    };
    let Some(at) = (reports.iter()).position(|report| matches!(report, RunReport::Ended(_))) else {
        return reports;
    };
    let (stopped, failed) = match &reports[at] {
        RunReport::Ended(RunEnd::Stopped) => (true, false),
        RunReport::Ended(RunEnd::Failed { .. } | RunEnd::Moved(_)) => {
            (false, watch.named_lock.get())
        }
        _ => return reports,
    };
    let Some(noted) = lock.after(before, stopped, failed) else {
        return reports;
    };
    if failed {
        reports[at] = RunReport::Ended(RunEnd::Failed {
            said: lock::found(lock),
            hooks: Vec::new(),
        });
    }
    reports.insert(at, RunReport::Locked(noted));
    reports
}

/// The report of a run that ended as `end`, once its ender is let go.
fn ended(watch: &Watch<'_>, end: RunEnd) -> RunReport {
    *watch.ender.lock().unwrap_or_else(PoisonError::into_inner) = None;
    RunReport::Ended(end)
}

/// `HEAD`'s message, as git keeps it, and where `HEAD` is: the message is its commit's.
fn message(git: &Git) -> Result<(String, commit::Head), String> {
    let head = head::read(git)?;
    let id = head.id.as_deref().unwrap_or("HEAD");
    let words = ["log", "-1", "--no-show-signature", "--format=%B", id, "--"];
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let out = git
        .run(&words, &[], commit::MAX_MESSAGE)
        .map_err(|e| e.to_string())?;
    Ok((String::from_utf8_lossy(&out).into_owned(), head))
}

/// The last subjects, newest first, each as git gives it, lossily: none before the first
/// commit, or if git fails.
fn subjects(git: &Git) -> Vec<String> {
    let count = format!("-{}", super::agent::SUBJECTS);
    let words = [
        "log",
        &count,
        "--no-show-signature",
        "--format=%s",
        "HEAD",
        "--",
    ];
    let words: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let Ok(out) = git.run(&words, &[], MAX_SUBJECTS) else {
        return Vec::new();
    };
    (String::from_utf8_lossy(&out).lines())
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The most bytes of subjects read.
const MAX_SUBJECTS: usize = 64 * 1024;

/// A commit to run.
struct Commit {
    git: Git,
    kind: CommitKind,
    switches: CommitSwitches,
    message: Option<Vec<u8>>,
    target: Option<String>,
    /// Where `HEAD` was just before git began.
    began: commit::Head,
}

impl Commit {
    /// Runs it to its end, a stop or the root's revocation, sending what it writes; `false`
    /// from `send` ends it.
    fn run(self, watch: &Watch<'_>, send: &mut impl FnMut(RunReport) -> bool) -> RunEnd {
        let words = commit::args(self.kind, self.switches, self.target.as_deref());
        let input = self.message.filter(|_| commit::takes_message(self.kind));
        let streamed = match stream(&self.git, &words, input, watch, send, false) {
            Ok(streamed) => streamed,
            Err(why) => return RunEnd::Refused(why),
        };
        match streamed.status {
            _ if streamed.stopped => RunEnd::Stopped,
            Ok(status) if status.success() => RunEnd::Done,
            Ok(_) => {
                if let Some(said) = head::moved_while_hooks_ran(&self.git, self.kind, &self.began) {
                    return RunEnd::Moved(said);
                }
                let hooks = hooks_of(&self.git)
                    .map(|dir| commit::hooks_present(&dir, self.switches.no_verify))
                    .unwrap_or_default();
                RunEnd::Failed {
                    said: commit::failed(&hooks),
                    hooks,
                }
            }
            Err(why) => RunEnd::Failed {
                said: format!("commit failed: {why}"),
                hooks: Vec::new(),
            },
        }
    }
}

/// The hooks directory git uses for this repository, `core.hooksPath` respected.
fn hooks_of(git: &Git) -> Option<PathBuf> {
    super::read::git_path(git, "hooks")
}

#[cfg(test)]
mod tests;
