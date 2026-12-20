//! The tree's read of a repository's open pull requests in two steps (ADR 0243, as amended): the
//! list without what makes a large repository's answer slow, then the review and the checks, by
//! number, of those a row shows.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread
//! and waits for `gh`.
//!
//! - Every run is `gh pr list` or `gh pr view` by number, bounded as [`super::git`]'s.
//! - The second step has at most [`MAX_CHECKED`] runs, [`AT_ONCE`] at once, and one time for all
//!   of them: what it does not reach has none, and what the list found stays.

pub mod tie;

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_core::project::same_place;

use super::git::{OpenPull, answered, list_open};
use crate::git::ties::short;
use crate::git::{Gh, GhRepo, RUN_LIMIT};
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::ReadAsked;
use crate::vcs::pr::LIGHT_LIST_FIELDS;
use crate::vcs::pr::status::{CHECKS_FIELDS, PullChecks, read_checks};
use tie::Tie;

/// The most pull requests whose review and checks one read asks for.
pub const MAX_CHECKED: usize = 16;
/// The most of those runs at once.
const AT_ONCE: usize = 4;
/// The time all of those runs have together.
pub const CHECKS_LIMIT: Duration = RUN_LIMIT;
/// The most bytes of one answer read: a pull request's checks, some hundreds of them.
const MAX_CHECKS: usize = 1024 * 1024;

/// The open pull requests of `repo` whose heads are in it, not in a fork, without their reviews
/// and checks, `gh` run in `cwd`, an empty private directory; and whether `gh` gave as many as it
/// was asked for, forks' among them, so that there may be more.
///
/// # Errors
///
/// Why `gh` gave no answer.
pub fn light_list(gh: &Gh, repo: &GhRepo, cwd: &Path) -> Result<(Vec<OpenPull>, bool), String> {
    list_open(gh, repo, cwd, (LIGHT_LIST_FIELDS, false))
}

/// Adds to `open`, a list that came back full, those of `repo` that the login `gh` uses opened and
/// that are not in it, as [`light_list`] reads them: whether there were any.
///
/// # Errors
///
/// Why `gh` gave no answer.
pub fn add_mine(
    gh: &Gh,
    repo: &GhRepo,
    cwd: &Path,
    open: &mut Vec<OpenPull>,
) -> Result<bool, String> {
    let (mut mine, _) = list_open(gh, repo, cwd, (LIGHT_LIST_FIELDS, true))?;
    mine.retain(|pull| !open.iter().any(|listed| listed.number == pull.number));
    let any = !mine.is_empty();
    open.append(&mut mine);
    Ok(any)
}

/// The numbers of `open` whose review and checks are read, at most [`MAX_CHECKED`]: those of the
/// worktrees the open spaces hold, in the order `asked` gives them, the space in front's first;
/// then the others the record calls open, as one whose worktree is gone; then those of the other
/// worktrees `listed`. A worktree's is its branch's, else the one `ties` gives it.
pub fn to_check(
    asked: &ReadAsked,
    open: &[OpenPull],
    ties: &[Tie],
    listed: &[Worktree],
) -> Vec<u64> {
    let of = |worktree: &Worktree| {
        let branch = short(worktree.branch.as_deref()?);
        let named = open.iter().find(|pull| pull.branch == branch);
        let tied = |tie: &&Tie| tie.worktrees.iter().any(|p| same_place(p, &worktree.path));
        (named.map(|pull| pull.number)).or_else(|| ties.iter().find(tied).map(|tie| tie.number))
    };
    let held = (asked.held.iter())
        .filter_map(|path| listed.iter().find(|w| same_place(&w.path, path)))
        .filter_map(of);
    let recorded = (asked.open.iter().copied()).filter(|n| open.iter().any(|p| p.number == *n));
    let mut numbers = Vec::new();
    for number in held.chain(recorded).chain(listed.iter().filter_map(of)) {
        if numbers.len() == MAX_CHECKED {
            break;
        }
        if !numbers.contains(&number) {
            numbers.push(number);
        }
    }
    numbers
}

/// The review and checks of each pull request of `repo` numbered in `numbers`, [`AT_ONCE`] read
/// at once and all of them `within` one time, `gh` run in `cwd`, an empty private directory. One
/// whose run failed, or that the time left out, has none.
pub(crate) fn read_all_checks(
    gh: &Gh,
    repo: &GhRepo,
    numbers: &[u64],
    cwd: &Path,
    within: Duration,
) -> Vec<PullChecks> {
    let end = Instant::now() + within;
    let next = AtomicUsize::new(0);
    let all = Mutex::new(Vec::new());
    let read = || {
        while let Some(&number) = numbers.get(next.fetch_add(1, Ordering::Relaxed)) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            match read_one(gh, repo, number, cwd, left) {
                Ok(checks) => (all.lock().unwrap_or_else(PoisonError::into_inner)).push(checks),
                Err(why) => log::info!("the checks of #{number} were not read: {why}"),
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..AT_ONCE.min(numbers.len()) {
            let helper = std::thread::Builder::new().name("oso-pull-checks".into());
            if helper.spawn_scoped(scope, read).is_err() {
                // This thread reads what the helpers do not.
                break;
            }
        }
        read();
    });
    all.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Pull request `number`'s review and checks, read `within` the time left.
fn read_one(
    gh: &Gh,
    repo: &GhRepo,
    number: u64,
    cwd: &Path,
    within: Duration,
) -> Result<PullChecks, String> {
    let n = number.to_string();
    let args = [
        "pr",
        "view",
        &n,
        "--repo",
        repo.as_str(),
        "--json",
        CHECKS_FIELDS,
    ];
    let out = answered(gh.run(repo, &args, cwd, MAX_CHECKS, within)?)?;
    read_checks(&out)
        .filter(|read| read.number == number)
        .ok_or_else(|| "gh gave an unexpected answer".to_owned())
}
