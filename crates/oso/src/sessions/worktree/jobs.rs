//! Worktree jobs as the app asks for them (ADR 0121): listing branches for `session-worktree`,
//! making a worktree, listing a repository's worktrees row by row, checking one before its
//! removal and removing it, and judging whether a session's work is merged at its turn's end. Each runs on the [`Pool`], only for a trusted root whose main
//! repository is trusted too, and tells the app what it found through the function the app
//! gives.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread.
//!
//! - Each job checks its root again before it runs anything: a project no longer trusted, or
//!   whose root is no longer the directory that was trusted, runs no git.
//! - A listing looks at every row without `gh` first, then asks `gh` only for the rows that
//!   need it, and for the person's listing the repository's open pull requests (ADR 0127, step
//!   5b-2). A newer listing stops an older one between rows.
//! - A removal runs every check again, in the same job as `git worktree remove`. Once they hold,
//!   it asks the app to clear the worktree (stop its idle sessions) and waits for the app's
//!   word before git removes it. git then runs with no time limit, on a thread of its own
//!   (`remove`).

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::checks::{self, Check, Depth, Looked, Removal, Unmerged};
use super::create::{self, Created, Order, Step};
use super::facts::RepoFacts;
use super::forecast::{self, Forecast};
use super::git::{Repo, said};
use super::landing::{Due, Fetches, Landing};
use super::merged::Merged;
use super::patch::Saved;
use super::pool::Pool;
use super::porcelain::Status;
use super::prepare::{self, Prepare, Prepared};
use crate::git::Gh;
use crate::git::MAX_SHORT;
use crate::git::TrustedRoot;
use crate::project::{Trusted, linked_worktree};
use crate::sessions::spaces::Member;
use crate::sessions::worker::SessionKey;
use reading::{Reading, stale};

/// Why a job refuses a repository whose main checkout is not trusted.
pub const MAIN_UNTRUSTED: &str =
    "Worktree sessions need the main repository trusted: trust-project it first";

/// The app's word that a removal whose checks hold may go on, once it has cleared the
/// worktree. Dropping it calls the removal off.
#[derive(Debug)]
pub struct Go(SyncSender<()>);

impl Go {
    /// The removal goes on.
    pub fn proceed(self) {
        let _ = self.0.send(());
    }
}

/// The trust a job is asked under: the project's root, and the roots the record of trusted
/// projects holds, which must hold the repository's main checkout too.
#[derive(Clone, Debug)]
pub struct Trust {
    pub root: TrustedRoot,
    pub trusted: Trusted,
}

impl Trust {
    /// The root in the record that `main`, the repository's main checkout as git spells it,
    /// is, if the record holds it.
    fn recorded(&self, main: &Path) -> Option<&Path> {
        (self.trusted.iter())
            .find(|known| oso_core::project::same_place(known, main))
            .map(PathBuf::as_path)
    }

    /// The trust of `path`, a directory a job found or made in `repo`, whose main checkout the
    /// record was found to hold. It looks at the disk.
    fn for_worktree(&self, path: PathBuf, repo: &Repo) -> TrustedRoot {
        let main = self.recorded(repo.main()).unwrap_or_else(|| repo.main());
        self.root.for_worktree(path, main)
    }
}

/// What a job found.
#[derive(Debug)]
pub enum Report {
    /// The worktrees of the repository at `root`, for the tree of `*Spaces*` (ADR 0131).
    Tree {
        root: PathBuf,
        result: Result<Vec<crate::sessions::list::Worktree>, String>,
    },
    /// The local branches, for `session-worktree`'s completion.
    Branches {
        token: u64,
        branches: Result<Vec<String>, String>,
    },
    /// A create job reached a step.
    Step { token: u64, step: Step },
    /// A create job ended: what it made, and the trust the new worktree's session takes.
    Created {
        token: u64,
        result: Result<(Created, TrustedRoot), String>,
    },
    /// A listing found this many linked worktrees; their rows follow.
    Listed {
        token: u64,
        result: Result<usize, String>,
    },
    /// One row of a listing.
    Row { token: u64, looked: Box<Looked> },
    /// The repository's open pull requests, each its head branch and its row's line (ADR 0127,
    /// step 5b-2), after every row.
    Pulls {
        token: u64,
        pulls: Vec<super::git::OpenPull>,
    },
    /// The open pull requests of the tree's repository at `root`, after its worktrees, without
    /// their reviews and checks; or why `gh` gave none (ADR 0243).
    TreePulls {
        root: PathBuf,
        read: Result<TreeRead, String>,
    },
    /// The reviews and checks read of the pull requests `TreePulls` gave: the others show none
    /// (ADR 0243, as amended).
    TreeChecks {
        root: PathBuf,
        checks: Vec<crate::vcs::pr::status::PullChecks>,
    },
    /// The state of the pull requests a space's record followed up, after those (ADR 0243).
    TreeFollowed { read: TreeFollowed },
    /// The repositories on GitHub that the remotes of a space's repositories name,
    /// `HOST/OWNER/NAME`, by their roots, for `+`'s prompt: none where no remote names one.
    RemotesNamed {
        token: u64,
        found: Vec<(PathBuf, Option<String>)>,
    },
    /// What `gh pr view` said of the pull request `asked` reads to add it by hand, with its
    /// repository on GitHub, or why it said nothing (ADR 0275, step 6a).
    PullViewed {
        token: u64,
        read: Result<(String, crate::vcs::pr::status::PullStatus), String>,
    },
    /// The repository on GitHub its remotes name, for a space's issue `#N` (ADR 0275).
    GithubOf { token: u64, repo: Option<String> },
    /// A merged pull request of `repo` (`HOST/OWNER/NAME`) merged the branch of the worktree at
    /// `path`, as a listing's or a removal's merged test found (ADR 0243), and whether its work
    /// landed (ADR 0275).
    MergedPull {
        path: PathBuf,
        repo: String,
        branch: String,
        pull: super::git::MergedPr,
        landed: bool,
    },
    /// What `gh` said of a listed row's branch, after every row; `clean`, when the row's look
    /// began, if it found nothing uncommitted or untracked there.
    Merged {
        token: u64,
        path: PathBuf,
        merged: Merged,
        clean: Option<Instant>,
    },
    /// Whether a listed row's branch, not landed, would merge into its landing branch cleanly
    /// (ADR 0287), after `gh`'s answers.
    Forecast {
        token: u64,
        path: PathBuf,
        forecast: Forecast,
    },
    /// Whether the work of the session `key`, whose turn ended with changes since its
    /// baseline, is merged (ADR 0121, "Merged work is not ready for review, as amended"), for
    /// the app's judgment `judgment`.
    WorkMerged {
        key: SessionKey,
        judgment: u64,
        merged: bool,
    },
    /// A removal's checks held again: the app clears the worktree, then says [`Go`].
    Clear { token: u64, path: PathBuf, go: Go },
    /// A removal's checks: what git ignores there, which the removal deletes, and its branch
    /// if it is not known to be merged; or the first check that refuses. An agent's removal
    /// whose branch is not merged ends with it too, having removed nothing, so that the person
    /// is asked (ADR 0220).
    Checked {
        token: u64,
        path: PathBuf,
        result: Result<Checked, Check>,
    },
    /// A removal ended, with what git ignored there, which went with it; the branch is kept
    /// either way.
    Removed {
        token: u64,
        path: PathBuf,
        result: Result<Vec<PathBuf>, String>,
        /// The patch a [`Asked::Saving`] removal saved its files in, if any (ADR 0331).
        saved: Option<Saved>,
    },
    /// A listing ended: every row and every answer of `gh` came. It follows every listing
    /// job that reached its repository, a stopped one too; one that could not open the
    /// repository sends [`Report::Listed`] with an error instead.
    ListEnded { token: u64 },
    /// What an agent's session tool needs to know before the person is asked (ADR 0121,
    /// step 6).
    ///
    /// A directory found is given with its trust, which a session started there takes.
    ///
    /// With it, the directories the new session also reads, each checked with its identity
    /// (ADR 0136, step 4b).
    Prepared {
        token: u64,
        result: Result<(Prepared, Option<TrustedRoot>, Vec<Member>), String>,
    },
}

/// What a tree's read of pull requests first found (ADR 0243): the repository asked about,
/// `HOST/OWNER/NAME`, its open pull requests, and the worktrees that those whose head branch is
/// no worktree's by name may be of.
#[derive(Clone, Debug)]
pub struct TreeRead {
    pub repo: String,
    pub open: Vec<super::git::OpenPull>,
    /// Whether `gh` gave as many as it was asked for, so that there may be more.
    pub full: bool,
    pub ties: Vec<super::open_pulls::tie::Tie>,
}

/// What it then found of those a space's record knows: the state of each followed up by number.
#[derive(Clone, Debug)]
pub struct TreeFollowed {
    pub repo: String,
    pub statuses: Vec<(u64, Result<crate::vcs::pr::status::PullStatus, String>)>,
    /// What the merged ones were judged, landed or not, and why a fetch first failed (ADR 0275).
    pub judged: Vec<crate::sessions::spaces::pulls::Judged>,
    pub fetch_failed: Option<String>,
}

/// What a removal's checks found, once none refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// What git ignores there, which the removal deletes.
    pub ignored: Vec<PathBuf>,
    /// Its branch, if it is not known to be merged: only the person's `y` removes it.
    pub unmerged: Option<Unmerged>,
    /// Its uncommitted and untracked files: none but for a [`Asked::Saving`] one (ADR 0331).
    pub status: Status,
    /// Its branch, as git lists it.
    pub branch: Option<String>,
}

/// How a removal was asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// The person's question named this many of what git ignores there, and the branch not
    /// merged, if it named one (ADR 0220): a removal that would delete more, or take a branch
    /// not merged that the question did not name as it was, is refused.
    Named {
        ignored: usize,
        unmerged: Option<Unmerged>,
    },
    /// An agent's `worktree_remove`, which asks no question once every check holds (Q14). One
    /// whose branch is not merged removes nothing and ends with [`Report::Checked`], so that the
    /// person is asked (ADR 0220).
    Unasked,
    /// An orchestrator's `worktree_remove` of a worktree that holds another space's session,
    /// which the person is asked about whatever its branch (ADR 0221): it removes nothing and
    /// ends with [`Report::Checked`] once every check holds, unlike [`Asked::Unasked`], which
    /// ends so only for a branch not merged.
    Asking,
    /// An orchestrator's unasked removal of its space's worktree (ADR 0331): landed or not, its
    /// uncommitted and untracked files saved as a patch first, or refused as check 2 refuses.
    Saving,
}

/// The jobs, run on a pool of their own.
#[derive(Clone)]
pub struct Jobs {
    pool: Pool,
    /// oso's state directory, where the empty directory for git's hooks is.
    state: Option<PathBuf>,
    /// `GH_HOST` in oso's environment, read once: the one host besides `github.com` that `gh`
    /// is asked about.
    gh_host: Option<String>,
    /// Claude Code's registry directory, as `registry::directory` gave it when the jobs were
    /// made: `None` if it is not known.
    registry: Option<PathBuf>,
    /// The landing settings as the configuration last gave them (ADR 0275).
    landing: Arc<Mutex<Landing>>,
    /// When each repository was last fetched for a landed judgment.
    fetches: Fetches,
    /// What listings forecast, by the pair of tips (ADR 0287).
    forecasts: forecast::Cache,
    /// The newest listing's number: an older listing stops.
    listing: Arc<AtomicU64>,
    /// The removals asked for and not yet ended.
    removals: remove::Removals,
    send: Arc<dyn Fn(Report) + Send + Sync>,
}

impl std::fmt::Debug for Jobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jobs").field("state", &self.state).finish()
    }
}

impl Jobs {
    /// Jobs whose reports go to `send`, keeping their private directory under `state`.
    pub fn new(
        state: Option<PathBuf>,
        registry: Option<PathBuf>,
        send: impl Fn(Report) + Send + Sync + 'static,
    ) -> Jobs {
        let gh_host = std::env::var("GH_HOST")
            .ok()
            .map(|host| host.trim().to_owned())
            .filter(|host| !host.is_empty());
        Jobs {
            pool: Pool::default(),
            state,
            gh_host,
            registry,
            landing: Arc::default(),
            fetches: Fetches::default(),
            forecasts: forecast::Cache::default(),
            listing: Arc::default(),
            removals: remove::Removals::default(),
            send: Arc::new(send),
        }
    }

    /// Runs `work` with the repository of `trust` on the pool, ahead of the jobs waiting if
    /// `first`; `failed` makes the report when the repository cannot be run in.
    fn on_repo(
        &self,
        trust: Trust,
        first: bool,
        work: impl FnOnce(&Trust, &Repo, &dyn Fn(Report)) + Send + 'static,
        failed: impl FnOnce(String) -> Report + Send + 'static,
    ) {
        let send = Arc::clone(&self.send);
        let state = self.state.clone();
        let job = move || {
            let repo = trust
                .root
                .check()
                .and_then(|()| repo(&trust, state.as_deref()));
            match repo {
                Ok(repo) => work(&trust, &repo, &*send),
                Err(why) => send(failed(why)),
            }
        };
        let started = if first {
            self.pool.run_first(job)
        } else {
            self.pool.run(job)
        };
        if !started {
            log::warn!("a worktree job was dropped: no thread could start");
        }
    }

    /// Lists the local branches of the repository, ahead of other jobs: a prompt waits.
    pub fn branches(&self, token: u64, trust: Trust) {
        self.on_repo(
            trust,
            true,
            move |_, repo, send| {
                send(Report::Branches {
                    token,
                    branches: repo.branches(),
                });
            },
            move |why| Report::Branches {
                token,
                branches: Err(why),
            },
        );
    }

    /// Makes the worktree `order` asks for.
    pub fn create(&self, token: u64, trust: Trust, order: Order) {
        self.on_repo(
            trust,
            false,
            move |trust, repo, send| {
                let progress = |step| send(Report::Step { token, step });
                let result = create::create(repo, &order, &progress, &|| trust.root.check()).map(
                    |created| {
                        let trusted = trust.for_worktree(created.path.clone(), repo);
                        (created, trusted)
                    },
                );
                send(Report::Created { token, result });
            },
            move |why| Report::Created {
                token,
                result: Err(why),
            },
        );
    }

    /// Looks at what an agent's session tool would do, before the person is asked.
    ///
    /// `with` are the directories the new session also reads, each with its repository's
    /// trust: each is checked as that repository's root or one of its linked worktrees.
    pub fn prepare(&self, token: u64, trust: Trust, what: Prepare, with: Vec<(Trust, PathBuf)>) {
        let state = self.state.clone();
        let removals = self.removals.clone();
        self.on_repo(
            trust,
            true,
            move |trust, repo, send| {
                let root = &trust.root;
                let readable = (with.iter())
                    .map(|(trust, dir)| readable_in(trust, dir, state.as_deref()))
                    .collect::<Result<Vec<Member>, String>>();
                let result = prepare::prepare(repo, &what).and_then(|prepared| {
                    // git may be deleting it: a session started there would lose its files.
                    if let Prepared::Directory(directory) = &prepared
                        && let Some(why) = removals.running_under(directory)
                    {
                        return Err(why);
                    }
                    let trusted = match &prepared {
                        // The root itself keeps the identity its check just held.
                        Prepared::Directory(directory) if directory == root.path() => {
                            Some(root.clone())
                        }
                        Prepared::Directory(directory) => {
                            Some(trust.for_worktree(directory.clone(), repo))
                        }
                        Prepared::Worktree { .. } => None,
                    };
                    Ok((prepared, trusted, readable?))
                });
                send(Report::Prepared { token, result });
            },
            move |why| Report::Prepared {
                token,
                result: Err(why),
            },
        );
    }

    /// Runs the checks of a removal of the worktree at `path`, in order.
    pub fn check(&self, token: u64, trust: Trust, path: PathBuf, snapshot: Snapshot) {
        let failed_path = path.clone();
        let reading = self.reading();
        let registry = self.registry.clone();
        let removals = self.removals.clone();
        self.on_repo(
            trust,
            false,
            move |_, repo, send| {
                let result = if removals.running_at(&path) {
                    Err(Check::Removing)
                } else {
                    check(
                        repo,
                        &reading,
                        registry.as_deref(),
                        (&path, &snapshot, Depth::UntilRefused),
                        send,
                    )
                };
                send(Report::Checked {
                    token,
                    path,
                    result,
                });
            },
            move |why| Report::Checked {
                token,
                path: failed_path,
                result: Err(Check::Unknown(why)),
            },
        );
    }
}

/// `dir`, a directory a new session also reads, checked in the repository `trust` names, with
/// `state` oso's state directory: the root still the one trusted, and `dir` that root or one
/// of its linked worktrees itself (ADR 0136, step 4b). It runs git, so it belongs off the UI
/// thread.
///
/// # Errors
///
/// Why not, in words for the agent or the echo area.
pub fn readable_in(trust: &Trust, dir: &Path, state: Option<&Path>) -> Result<Member, String> {
    trust.root.check()?;
    prepare::readable(&repo(trust, state)?, dir)
}

/// git in the main checkout of the repository of `trust`, with the empty private directory
/// for hooks under `state`, if that main checkout is trusted too.
fn repo(trust: &Trust, state: Option<&Path>) -> Result<Repo, String> {
    let state = state.ok_or("oso has no state directory, so it runs no git for worktrees")?;
    let hooks = crate::git::empty_hooks(state, "worktrees")?;
    let main = main_of(trust.root.path(), &hooks)?;
    // Worktrees take their trust from the main repository (ADR 0114).
    if trust.recorded(&main).is_none() {
        return Err(MAIN_UNTRUSTED.to_owned());
    }
    Repo::open(&main, &hooks)
}

/// The main checkout of the repository `project` is in: `project` itself, or the main
/// repository a linked worktree's claim names and which records it back.
fn main_of(project: &Path, hooks: &Path) -> Result<PathBuf, String> {
    let probe = Repo::open(project, hooks)?;
    let args = ["rev-parse", "--path-format=absolute", "--git-common-dir"];
    let out = probe.run(&args, MAX_SHORT).map_err(|e| said(&e))?;
    let common = PathBuf::from(String::from_utf8_lossy(&out).trim());
    let main = match (common.file_name(), common.parent()) {
        (Some(name), Some(main)) if name == ".git" => main.to_owned(),
        _ => return Err("Worktree sessions need a repository with a .git directory".to_owned()),
    };
    if oso_core::project::same_place(&main, project) || linked_worktree(&main, project).is_some() {
        Ok(main)
    } else {
        Err("This worktree's repository does not record it".to_owned())
    }
}

/// The checks of a removal of the worktree at `path`: what git ignores there and its branch if
/// it has not landed, or the first check that refuses. What merged its branch is sent on. Work
/// merged but not landed, or pushed and not known merged, is judged again after a fetch of the
/// main lines when one is due (ADR 0275).
fn check(
    repo: &Repo,
    reading: &Reading,
    registry: Option<&Path>,
    (path, snapshot, depth): (&Path, &Snapshot, Depth),
    send: &dyn Fn(Report),
) -> Result<Checked, Check> {
    let listed = repo.worktrees().map_err(Check::Unknown)?;
    let Some(listed) = listed
        .into_iter()
        .skip(1)
        .find(|w| oso_core::project::same_place(&w.path, path))
    else {
        return Err(Check::NotLinked(
            "it is not a linked worktree of this repository".to_owned(),
        ));
    };
    let gh = Gh::find(repo.main());
    let mut facts = reading.facts(repo, &snapshot.hosted, registry);
    let held = snapshot.held(&listed.path, (&facts.hosted_idle, &facts.hosted_shell));
    let look = |facts: &RepoFacts| {
        let listed = listed.clone();
        checks::look(repo, gh.as_ref(), facts, listed, &held, depth)
    };
    let mut looked = look(&facts);
    let hosted = (&snapshot.hosted[..], registry);
    if stale(&looked, &facts, &held)
        && let Some(fresh) = reading.refetched(repo, &facts, Due::Background, hosted)
    {
        facts = fresh;
        looked = look(&facts);
    }
    let unmerged = match checks::removable_at(&looked, &held, depth)? {
        Removal::Merged => None,
        Removal::Unmerged(unmerged) => Some(unmerged),
    };
    // What merged it goes to its space's record, removed or not (ADR 0243).
    if let (Some(merged), Some(branch), Some((_, github))) =
        (&looked.merged, &looked.listed.branch, &facts.github)
        && let Some(pull) = merged.pull()
    {
        send(Report::MergedPull {
            path: path.to_owned(),
            repo: github.as_str().to_owned(),
            branch: branch.clone(),
            pull: pull.clone(),
            landed: merged.is_landed(),
        });
    }
    Ok(Checked {
        ignored: looked.ignored,
        unmerged,
        // Only a saving removal gets past check 2 with any.
        status: looked.status.unwrap_or_default(),
        branch: looked.listed.branch,
    })
}

mod judge;
mod list;
mod reading;
mod remove;
mod snapshot;
mod tree;

#[cfg(test)]
pub use remove::Phase;
pub use remove::{Running, Stop, for_agent};
#[cfg(all(test, unix))]
pub use remove::{STOPPED_BEFORE_GIT, STOPPED_IN_GIT};
pub use snapshot::Snapshot;

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::path::PathBuf;

    use super::Snapshot;
    use crate::sessions::worktree::checks::{self, Check, Held, HostedSession};
    use crate::sessions::worktree::foreign::ForeignSession;

    fn session(name: &str, pid: u32, settled: bool) -> HostedSession {
        HostedSession {
            directory: PathBuf::from(format!("/r/.claude/worktrees/w/{name}")),
            name: name.to_owned(),
            pid: Some(pid),
            settled,
            review: false,
            stale_screen: false,
        }
    }

    #[test]
    fn a_hosted_session_is_busy_unless_its_screen_and_the_registry_say_idle() {
        let snapshot = Snapshot {
            sessions: vec![
                session("working", 1, false),
                session("idle-but-registry-busy", 2, true),
                session("idle", 3, true),
                session("not-in-the-registry", 4, true),
            ],
            ..Snapshot::default()
        };
        let idle: HashSet<u32> = [1, 3].into();
        let none = HashSet::new();
        let held = snapshot.held(&PathBuf::from("/r/.claude/worktrees/w"), (&idle, &none));
        assert_eq!(
            held.busy,
            ["working", "idle-but-registry-busy", "not-in-the-registry"]
        );
        assert!(held.shell.is_empty());
        let elsewhere = snapshot.held(&PathBuf::from("/r/.claude/worktrees/v"), (&idle, &none));
        assert!(elsewhere.busy.is_empty());
    }

    /// A session whose screen could not be read is busy even when its last state was settled,
    /// and the refusal says why its state may be old (ADR 0121, Q6 as amended).
    #[test]
    fn a_stale_session_is_busy_and_named_with_why_its_state_may_be_old() {
        let stale = HostedSession {
            stale_screen: true,
            ..session("r2b", 1, true)
        };
        let snapshot = Snapshot {
            sessions: vec![stale],
            ..Snapshot::default()
        };
        let idle: HashSet<u32> = [1].into();
        let held = snapshot.held(
            &PathBuf::from("/r/.claude/worktrees/w"),
            (&idle, &HashSet::new()),
        );
        assert_eq!(
            Check::Busy(held.busy).why(),
            "session r2b (its terminal is scrolled back and its screen could not be read) in it \
             is busy"
        );
    }

    /// A session ready for review that is not busy is named for a removal's question about a
    /// branch not merged (ADR 0220); one the registry keeps busy is busy, not named.
    #[test]
    fn a_session_ready_for_review_and_not_busy_is_named_for_the_question() {
        let review = |name, pid| HostedSession {
            review: true,
            ..session(name, pid, true)
        };
        let snapshot = Snapshot {
            sessions: vec![
                review("done", 1),
                review("still-busy", 2),
                session("idle", 3, true),
            ],
            ..Snapshot::default()
        };
        let idle: HashSet<u32> = [1, 3].into();
        let held = snapshot.held(
            &PathBuf::from("/r/.claude/worktrees/w"),
            (&idle, &HashSet::new()),
        );
        assert_eq!(held.review, ["done"]);
        assert_eq!(held.busy, ["still-busy"]);
    }

    /// A session settled on screen whose registry says `shell` is named apart, so that the
    /// refusal says a background shell runs; one that works is busy whatever the registry says.
    #[test]
    fn a_settled_session_with_a_background_shell_is_named_apart() {
        let snapshot = Snapshot {
            sessions: vec![
                session("working-shell", 1, false),
                session("settled-shell", 2, true),
            ],
            foreign: vec![ForeignSession {
                directory: "/r/.claude/worktrees/w".into(),
                driver: Some("opencode".into()),
            }],
            ..Snapshot::default()
        };
        let (idle, shell): (HashSet<u32>, HashSet<u32>) = (HashSet::new(), [1, 2].into());
        let held = snapshot.held(&PathBuf::from("/r/.claude/worktrees/w"), (&idle, &shell));
        assert_eq!(held.busy, ["working-shell"]);
        assert_eq!(held.shell, ["settled-shell"]);
        assert_eq!(held.foreign, [Some("opencode".to_owned())], "ADR 0341");
        assert_eq!(
            checks::held_refusal(&held),
            Some(Check::Busy(vec!["working-shell".into()]))
        );
        let only = Held {
            busy: Vec::new(),
            ..held
        };
        let refused = checks::held_refusal(&only).unwrap();
        assert_eq!(refused, Check::Shell(vec!["settled-shell".into()]));
        assert!(
            refused.why().contains("background shell"),
            "{}",
            refused.why()
        );
    }
}
