//! A repository's worktrees listed for `*Worktrees*` (ADR 0121, `worktree-list`): every row
//! looked at without `gh` first, with what it holds on this machine only (ADR 0275, section
//! 3), then, for the person's listing, the repository's open pull requests (ADR 0127, step
//! 5b-2), then what `gh` says of the rows whose merge it alone can tell.
//! Once the rows are out, the main lines are fetched if that is due (ADR 0275: the person's
//! listing once a minute, an agent's once in five), and each row not landed is judged again.
//! A newer listing of the person's stops an older one between rows; an agent's runs until it is
//! told to stop, and asks `gh` for no open pull request.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the reports go back as the other
//! jobs' do.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use super::super::checks::{self, Depth};
use super::super::facts::RepoFacts;
use super::super::git::Repo;
use super::super::landing::Due;
use super::super::leftovers;
use super::super::merged::{self, Merged};
use super::reading::Reading;
use super::{Jobs, Report, Snapshot, Trust, remove};
use crate::git::Gh;

impl Jobs {
    /// Lists the linked worktrees of the repository, a row each as it is looked at, then what
    /// `gh` says of the rows that need it. A newer listing stops this one.
    pub fn list(&self, token: u64, trust: Trust, snapshot: Snapshot) {
        let number = self.listing.fetch_add(1, Ordering::SeqCst) + 1;
        let newest = Arc::clone(&self.listing);
        self.list_while(token, (trust, true, Due::Person), snapshot, move || {
            newest.load(Ordering::SeqCst) == number
        });
    }

    /// Lists as [`Self::list`] does, for an agent's `worktree_list`, until `stop` is set: no
    /// listing of the person's stops it, and it stops none of theirs.
    pub fn list_for_agent(
        &self,
        token: u64,
        trust: Trust,
        snapshot: Snapshot,
        stop: Arc<AtomicBool>,
    ) {
        // An agent's listing asks `gh` for no open pull request (ADR 0127, step 5b-2).
        self.list_while(
            token,
            (trust, false, Due::Background),
            snapshot,
            move || !stop.load(Ordering::SeqCst),
        );
    }

    /// Lists as [`Self::list`] does, for a space's finish (ADR 0275), until `stop` is set,
    /// fetching as the person's listing may: no listing stops it, and it stops none. It asks
    /// `gh` for no open pull request.
    pub fn list_for_finish(
        &self,
        token: u64,
        trust: Trust,
        snapshot: Snapshot,
        stop: Arc<AtomicBool>,
    ) {
        self.list_while(token, (trust, false, Due::Person), snapshot, move || {
            !stop.load(Ordering::SeqCst)
        });
    }

    /// A listing that goes on while `live` says so, and says when it ended. The person's
    /// listing and a finish's may fetch once a minute, an agent's once in five (ADR 0275).
    fn list_while(
        &self,
        token: u64,
        (trust, pulls, due): (Trust, bool, Due),
        snapshot: Snapshot,
        live: impl Fn() -> bool + Send + 'static,
    ) {
        let reading = self.reading();
        let registry = self.registry.clone();
        let removals = self.removals.clone();
        self.on_repo(
            trust,
            false,
            move |_, repo, send| {
                // One stopped while it waited for a thread runs nothing.
                if live() {
                    let looking = Looking {
                        snapshot: &snapshot,
                        reading: &reading,
                        due,
                        registry: registry.as_deref(),
                        removals: &removals,
                    };
                    list(repo, &looking, &live, (token, pulls), send);
                }
                send(Report::ListEnded { token });
            },
            move |why| Report::Listed {
                token,
                result: Err(why),
            },
        );
    }
}

/// What a listing looks with besides the repository.
struct Looking<'a> {
    snapshot: &'a Snapshot,
    reading: &'a Reading,
    /// How soon a fetch of the main lines may run again before the rows are read.
    due: Due,
    /// Claude Code's registry directory, `None` if it is not known.
    registry: Option<&'a Path>,
    /// The removals that run, whose rows say so.
    removals: &'a remove::Removals,
}

/// A listing's work: every row looked at without `gh`, then `gh` asked for the rows that need
/// it, while `live` says no newer listing was asked for.
fn list(
    repo: &Repo,
    looking: &Looking<'_>,
    live: &dyn Fn() -> bool,
    (token, pulls): (u64, bool),
    send: &dyn Fn(Report),
) {
    let Looking {
        snapshot,
        reading,
        due,
        registry,
        removals,
    } = *looking;
    let listed = match repo.worktrees() {
        Ok(listed) => listed,
        Err(why) => {
            return send(Report::Listed {
                token,
                result: Err(why),
            });
        }
    };
    // The first is the main worktree.
    let linked: Vec<_> = listed.into_iter().skip(1).collect();
    send(Report::Listed {
        token,
        result: Ok(linked.len()),
    });
    let gh = Gh::find(repo.main());
    let facts = reading.facts(repo, &snapshot.hosted, registry);
    // The stash is the repository's: read once for every row (ADR 0275, section 3).
    let stashes = leftovers::stashes(repo);
    let mut open = Vec::new();
    for listed in linked {
        if !live() {
            return;
        }
        let held = snapshot.held(&listed.path, (&facts.hosted_idle, &facts.hosted_shell));
        let mut looked = checks::look(repo, gh.as_ref(), &facts, listed, &held, Depth::Local);
        looked.removing = removals.running_at(&looked.listed.path);
        looked.leftovers = Some(leftovers::read(repo, &facts, &looked.listed, &stashes));
        let landed = looked.merged.as_ref().is_some_and(Merged::is_landed);
        if let (Some(tip), Some(branch), false) = (&looked.tip, &looked.listed.branch, landed) {
            open.push(Open {
                path: looked.listed.path.clone(),
                branch: branch.clone(),
                tip: tip.clone(),
                clean: looked.clean().then_some(looked.looked_at),
                pending: looked.gh_pending.is_some(),
            });
        }
        send(Report::Row {
            token,
            looked: Box::new(looked),
        });
    }
    // The rows first, then fresh refs if a fetch is due, which may land what they showed as
    // not landed (ADR 0275).
    let fresh = (!open.is_empty() && live())
        .then(|| reading.refetched(repo, &facts, due, (&snapshot.hosted, registry)))
        .flatten();
    let refreshed = fresh.is_some();
    let facts = fresh.unwrap_or(facts);
    if let Some(gh) = &gh
        && pulls
        && live()
        && let Some((_, github)) = &facts.github
        && let Ok(pulls) = super::super::git::open_pulls(gh, github, repo.hooks())
    {
        send(Report::Pulls { token, pulls });
    }
    judge_again(
        repo,
        (gh.as_ref(), &facts),
        (open, refreshed),
        live,
        (token, send),
    );
}

/// Judges again each of the rows in `open` that `gh` is still to be asked about, or all of them
/// when the refs were `refreshed` by a fetch, and sends what it finds, while `live`.
fn judge_again(
    repo: &Repo,
    (gh, facts): (Option<&Gh>, &RepoFacts),
    (open, refreshed): (Vec<Open>, bool),
    live: &dyn Fn() -> bool,
    (token, send): (u64, &dyn Fn(Report)),
) {
    for row in open {
        if !live() {
            return;
        }
        // A row ancestry answered stays as it was unless the refs moved.
        if !row.pending && !refreshed {
            continue;
        }
        let merged = match gh {
            Some(gh) if row.pending => {
                merged::by_pull_request(repo, gh, facts, &row.branch, &row.tip)
            }
            gh => merged::merged(repo, gh, facts, &row.branch, &row.tip),
        };
        let merged = merged.noted(facts.fetch_failed.as_deref());
        // What merged it goes to its space's record, for the person's listing and an agent's
        // alike (ADR 0243).
        if let (Some(pull), Some((_, github))) = (merged.pull(), &facts.github) {
            send(Report::MergedPull {
                path: row.path.clone(),
                repo: github.as_str().to_owned(),
                branch: row.branch.clone(),
                pull: pull.clone(),
                landed: merged.is_landed(),
            });
        }
        send(Report::Merged {
            token,
            path: row.path,
            merged,
            clean: row.clean,
        });
    }
}

/// A row whose branch has not landed, which `gh` or a fetch may change: its worktree, branch
/// and tip, when its changes were read if it is clean, and whether `gh` is still to be asked.
struct Open {
    path: PathBuf,
    branch: String,
    tip: String,
    clean: Option<Instant>,
    pending: bool,
}
