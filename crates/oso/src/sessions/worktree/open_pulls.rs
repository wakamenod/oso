//! The tree's read of a repository's open pull requests in two steps (ADR 0243, as amended): the
//! list without what makes a large repository's answer slow, then the review and the checks, by
//! number, of those a row shows.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's thread
//! and waits for `gh`.
//!
//! - Every run is `gh pr list` or `gh pr view` by number, bounded as [`super::git`]'s.
//! - The second step has at most [`MAX_CHECKED`] runs, [`AT_ONCE`] at once, and one time for all
//!   of them: what it does not reach has no line, and what the list found stays.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use oso_core::project::same_place;

use super::git::{OpenPull, answered, list_open};
use crate::git::{Gh, GhRepo, RUN_LIMIT};
use crate::sessions::list::Worktree;
use crate::sessions::spaces::pulls::ReadAsked;
use crate::vcs::pr::status::{CHECKS_FIELDS, read_checks};
use crate::vcs::pr::write::open_summary;
use crate::vcs::pr::{Counts, LIGHT_LIST_FIELDS};

/// The most pull requests whose review and checks one read asks for.
pub const MAX_CHECKED: usize = 16;
/// The most of those runs at once.
const AT_ONCE: usize = 4;
/// The time all of those runs have together.
pub const CHECKS_LIMIT: Duration = RUN_LIMIT;
/// The most bytes of one answer read: a pull request's checks, some hundreds of them.
const MAX_CHECKS: usize = 1024 * 1024;

/// The open pull requests of `repo` whose heads are in it, not in a fork, without their reviews
/// and checks, `gh` run in `cwd`, an empty private directory.
///
/// # Errors
///
/// Why `gh` gave no answer.
pub fn light_list(gh: &Gh, repo: &GhRepo, cwd: &Path) -> Result<Vec<OpenPull>, String> {
    list_open(gh, repo, cwd, LIGHT_LIST_FIELDS)
}

/// The line of `pull` with no review or checks known.
pub fn plain_line(pull: &OpenPull) -> String {
    open_summary(pull.number, pull.draft, None, Counts::default())
}

/// The numbers of `open` whose review and checks are read, at most [`MAX_CHECKED`]: those of the
/// worktrees the open spaces hold, in the order `asked` gives them, the space in front's first;
/// then the others the record calls open, as one whose worktree is gone; then those of the other
/// worktrees `listed`.
pub fn to_check(asked: &ReadAsked, open: &[OpenPull], listed: &[Worktree]) -> Vec<u64> {
    let of = |worktree: &Worktree| {
        let branch = worktree.branch.as_deref()?;
        let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        let pull = open.iter().find(|pull| pull.branch == branch)?;
        Some(pull.number)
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

/// The line of each pull request of `repo` numbered in `numbers`, with its review and checks,
/// [`AT_ONCE`] read at once and all of them `within` one time, `gh` run in `cwd`, an empty
/// private directory. One whose run failed, or that the time left out, has none.
pub fn checked_lines(
    gh: &Gh,
    repo: &GhRepo,
    numbers: &[u64],
    cwd: &Path,
    within: Duration,
) -> Vec<(u64, String)> {
    let end = Instant::now() + within;
    let next = AtomicUsize::new(0);
    let lines = Mutex::new(Vec::new());
    let read = || {
        while let Some(&number) = numbers.get(next.fetch_add(1, Ordering::Relaxed)) {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            match checked_line(gh, repo, number, cwd, left) {
                Ok(line) => {
                    (lines.lock().unwrap_or_else(PoisonError::into_inner)).push((number, line))
                }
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
    lines.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// Pull request `number`'s line, its review and checks read `within` the time left.
fn checked_line(
    gh: &Gh,
    repo: &GhRepo,
    number: u64,
    cwd: &Path,
    within: Duration,
) -> Result<String, String> {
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
    let read = read_checks(&out)
        .filter(|read| read.number == number)
        .ok_or("gh gave an unexpected answer")?;
    Ok(open_summary(number, read.draft, read.review, read.counts))
}
