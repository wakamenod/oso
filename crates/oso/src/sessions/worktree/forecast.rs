//! A merge forecast (ADR 0287): whether a worktree's branch would merge into its landing branch
//! without conflicts, and which files would conflict, read with `git merge-tree --write-tree`
//! on a listing's thread, for `*Worktrees*` and `worktree_list`.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; this runs on a worktree job's
//! thread and waits for git.
//!
//! - **Read only.** No ref, index or work tree is written. `merge-tree` writes the merged
//!   trees and blobs as objects, so each run gets an object directory of its own under oso's
//!   state directory, with the repository's objects as its alternate, and the directory is
//!   removed after the run: the repository gains no object.
//! - **Nothing of the repository's runs.** A merge driver the repository's configuration
//!   defines (`merge.NAME.driver`) would run a command, so a repository with one is not
//!   forecast; `merge.renormalize` is off, so no filter runs. Hooks and the file system monitor
//!   are off for every git run oso makes.
//! - **Bounded.** Only ids go to git, each run within the runner's 10 s, at most
//!   [`MAX_ROWS`] rows a listing; what was forecast is kept by the pair of tips
//!   ([`Cache`]), so a listing with nothing moved runs no `merge-tree`.
//! - **The landing branch:** the first remote's, `origin` first, in the order the landing
//!   settings name them (ADR 0275), never the branch's own copy; with no remote, a local
//!   branch of those names.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use oso_platform::privacy::PrivateDir;

use super::facts::RepoFacts;
use super::git::{MAX_LISTING, Repo};
use super::landing::DEFAULT_LANDING;
use crate::git::{GitError, MAX_SHORT, for_git, printable};

/// The most rows one listing forecasts.
pub const MAX_ROWS: usize = 32;
/// The most conflicted files' names kept; the count goes on past it.
pub const MAX_FILES: usize = 20;
/// The most forecasts kept in the cache before it is emptied.
const MAX_CACHED: usize = 256;
/// The longest a conflicted file's name or a reason is kept.
const MAX_NAME: usize = 200;
/// Why a repository with a merge driver is not forecast.
pub const DRIVER: &str = "a merge driver is configured; oso runs none";

/// What the forecast of one branch found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forecast {
    /// The landing branch it was forecast against, by its short name, such as `origin/main`;
    /// `None` when there is none.
    pub into: Option<String>,
    /// What merging would do, or why it is not known.
    pub result: Result<Conflicts, String>,
}

/// The files a merge would leave conflicted: none when it merges cleanly.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Conflicts {
    /// How many files conflict.
    pub count: usize,
    /// The first [`MAX_FILES`] of them, by path, as git gives them.
    pub files: Vec<String>,
}

impl Forecast {
    /// The forecast as a row of `*Worktrees*` gives it, after two spaces.
    pub fn line(&self) -> String {
        let into = self.into.as_deref().map_or_else(
            || "merge forecast".to_owned(),
            |into| format!("merges into {}", crate::sessions::tools::quoted(into)),
        );
        match &self.result {
            Ok(conflicts) if conflicts.count == 0 => format!("{into}: clean"),
            Ok(conflicts) => {
                let files = if conflicts.count == 1 {
                    "file"
                } else {
                    "files"
                };
                let shown: Vec<&str> = conflicts.files.iter().take(3).map(String::as_str).collect();
                let more = conflicts.count.saturating_sub(shown.len());
                let mut line = format!(
                    "{into}: conflicts in {} {files}: {}",
                    conflicts.count,
                    shown.join(", ")
                );
                if more > 0 {
                    line.push_str(&format!(" and {more} more"));
                }
                line
            }
            Err(why) => format!("{into}: not known ({why})"),
        }
    }
}

/// What a forecast is kept by: the repository's main checkout, the landing tip and the
/// branch's tip.
type Key = (PathBuf, String, String);

/// What was forecast, by its [`Key`], and how many runs were made, so that each run's object
/// directory has a name of its own; shared by every job.
#[derive(Clone, Debug, Default)]
pub struct Cache {
    forecasts: Arc<Mutex<HashMap<Key, Conflicts>>>,
    runs: Arc<AtomicU64>,
}

impl Cache {
    fn get(&self, key: &Key) -> Option<Conflicts> {
        let cached = (self.forecasts.lock()).unwrap_or_else(PoisonError::into_inner);
        cached.get(key).cloned()
    }

    fn put(&self, key: Key, conflicts: Conflicts) {
        let mut cached = (self.forecasts.lock()).unwrap_or_else(PoisonError::into_inner);
        if cached.len() >= MAX_CACHED {
            cached.clear();
        }
        cached.insert(key, conflicts);
    }
}

/// What a listing forecasts with, read once for its rows: the repository's merge drivers, and
/// where the runs' object directories go.
#[derive(Debug)]
pub struct Forecaster<'a> {
    repo: &'a Repo,
    cache: &'a Cache,
    /// The landing branches set for the repository, `None` for the defaults.
    landing: Option<Vec<String>>,
    /// Why no row can be forecast, if none can: a merge driver, or no place for objects.
    refused: Option<String>,
    /// The private directory each run's object directory goes in.
    scratch: PathBuf,
}

impl<'a> Forecaster<'a> {
    /// A forecaster for `repo`'s rows, with `landing` the landing branches set for it.
    pub fn new(repo: &'a Repo, cache: &'a Cache, landing: Option<Vec<String>>) -> Self {
        let base = repo
            .hooks()
            .parent()
            .unwrap_or(repo.hooks())
            .join("forecast");
        let scratch = PrivateDir::open(&base).map(|dir| dir.path().to_owned());
        let refused = match (&scratch, drivers(repo)) {
            (Err(e), _) => Some(format!(
                "cannot make oso's directory for git's objects: {e}"
            )),
            (_, Err(why)) => Some(why),
            (_, Ok(true)) => Some(DRIVER.to_owned()),
            (Ok(_), Ok(false)) => None,
        };
        let scratch = scratch.unwrap_or(base);
        if refused.is_none() {
            clear_left(&scratch);
        }
        Forecaster {
            repo,
            cache,
            landing,
            refused,
            scratch,
        }
    }

    /// The forecast of `branch`, whose tip is `tip`, into its landing branch.
    pub fn forecast(&self, facts: &RepoFacts, branch: &str, tip: &str) -> Forecast {
        let Some(target) = target(self.repo, facts, self.landing.as_deref(), branch) else {
            return Forecast {
                into: None,
                result: Err("no landing branch".to_owned()),
            };
        };
        let into = Some(
            target
                .trim_start_matches("refs/remotes/")
                .trim_start_matches("refs/heads/")
                .to_owned(),
        );
        let result = match self.refused.clone() {
            Some(why) => Err(why),
            None => self.run(&target, tip),
        };
        Forecast { into, result }
    }

    fn run(&self, target: &str, tip: &str) -> Result<Conflicts, String> {
        let landed = match self.repo.git().resolve(target, "commit") {
            Ok(Some(id)) => id.as_str().to_owned(),
            Ok(None) => return Err("its landing branch cannot be read".to_owned()),
            Err(e) => return Err(short(&e)),
        };
        let key = (self.repo.main().to_owned(), landed.clone(), tip.to_owned());
        if let Some(conflicts) = self.cache.get(&key) {
            return Ok(conflicts);
        }
        let run = self.cache.runs.fetch_add(1, Ordering::Relaxed);
        let objects = self.scratch.join(format!("{}-{run}", std::process::id()));
        let conflicts = merge_tree(self.repo, &objects, &landed, tip)?;
        self.cache.put(key, conflicts.clone());
        Ok(conflicts)
    }
}

/// The landing branch `branch` is forecast against, by its full name: the first remote's,
/// `origin` first, ordered as `landing` names them (else `main`, then `master`, then the one
/// `HEAD` names), never `branch`'s own copy; with no remote, `refs/heads/NAME` for the first of
/// those names a local branch other than `branch` has.
pub fn target(
    repo: &Repo,
    facts: &RepoFacts,
    landing: Option<&[String]>,
    branch: &str,
) -> Option<String> {
    let names: Vec<&str> = match landing {
        Some(landing) => landing.iter().map(String::as_str).collect(),
        None => DEFAULT_LANDING.to_vec(),
    };
    let rank = |name: &str| names.iter().position(|n| *n == name).unwrap_or(usize::MAX);
    let ours = facts.landing_for(branch);
    let remote = facts.remotes.iter().find_map(|remote| {
        let prefix = format!("refs/remotes/{remote}/");
        (ours.iter())
            .filter_map(|full| Some((full.strip_prefix(&prefix)?, full)))
            .min_by(|(a, _), (b, _)| rank(a).cmp(&rank(b)).then(a.cmp(b)))
            .map(|(_, full)| full.clone())
    });
    if remote.is_some() || !facts.remotes.is_empty() {
        return remote;
    }
    names
        .into_iter()
        .filter(|name| *name != branch && crate::git::plain_branch(name))
        .map(|name| format!("refs/heads/{name}"))
        .find(|full| matches!(repo.git().resolve(full, "commit"), Ok(Some(_))))
}

/// Whether the repository's configuration defines a merge driver, which a merge would run.
///
/// # Errors
///
/// If git cannot say.
fn drivers(repo: &Repo) -> Result<bool, String> {
    let args = ["config", "--get-regexp", r"^merge\..*\.driver$"].map(OsStr::new);
    let out = repo
        .git()
        .output(&args, &[], MAX_SHORT)
        .map_err(|e| short(&e))?;
    match out.status.code() {
        // Found some, or so many that the output was cut.
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        _ if out.cut => Ok(true),
        status => Err(short(&GitError::Failed {
            status,
            stderr: out.stderr,
        })),
    }
}

/// What `git merge-tree --write-tree` finds merging `tip` into `landed`, both object ids, with
/// its objects written to `objects`, a directory made for it, which must not be there, and
/// removed after it.
///
/// # Errors
///
/// Why it is not known: git failed, ran too long, or is older than 2.38.
pub fn merge_tree(
    repo: &Repo,
    objects: &Path,
    landed: &str,
    tip: &str,
) -> Result<Conflicts, String> {
    let ours = alternate(repo)?;
    std::fs::create_dir(objects)
        .map_err(|e| format!("cannot make oso's directory for git's objects: {e}"))?;
    let own: OsString = for_git(objects).into_os_string();
    let args = [
        "-c",
        "merge.renormalize=false",
        "merge-tree",
        "--write-tree",
        "--name-only",
        "-z",
        "--no-messages",
        landed,
        tip,
    ]
    .map(OsStr::new);
    let set = [
        ("GIT_OBJECT_DIRECTORY", own.as_os_str()),
        ("GIT_ALTERNATE_OBJECT_DIRECTORIES", ours.as_os_str()),
    ];
    let output = repo.git().output(&args, &set, MAX_LISTING);
    let _ = std::fs::remove_dir_all(objects);
    let output = output.map_err(|e| short(&e))?;
    if output.cut {
        return Err(short(&GitError::TooLong));
    }
    match output.status.code() {
        Some(0 | 1) => Ok(conflicted(&output.stdout)),
        // An older git's usage.
        Some(129) => Err("needs git 2.38 or later".to_owned()),
        status => Err(short(&GitError::Failed {
            status,
            stderr: output.stderr,
        })),
    }
}

/// The repository's own objects, as `GIT_ALTERNATE_OBJECT_DIRECTORIES` takes them, for a run
/// whose objects go to a directory of oso's: a path git would split or unquote is refused.
///
/// # Errors
///
/// Why it cannot be given to git.
pub(super) fn alternate(repo: &Repo) -> Result<OsString, String> {
    let ours = repo.main().join(".git").join("objects");
    let ours = for_git(&ours).into_os_string();
    let separator = if cfg!(windows) { ';' } else { ':' };
    let text = ours.to_string_lossy();
    if text.contains(separator) || text.starts_with('"') {
        return Err("its repository's path cannot be given to git as an alternate".to_owned());
    }
    Ok(ours)
}

/// The conflicted files of what `merge-tree --write-tree --name-only -z --no-messages` wrote:
/// the tree's id, then each conflicted file's name, each ended by a NUL.
fn conflicted(out: &[u8]) -> Conflicts {
    let mut conflicts = Conflicts::default();
    let mut last: Option<&[u8]> = None;
    for name in out.split(|&b| b == 0).skip(1).take_while(|f| !f.is_empty()) {
        // A file conflicted at several stages may be named more than once.
        if last == Some(name) {
            continue;
        }
        last = Some(name);
        conflicts.count += 1;
        if conflicts.files.len() < MAX_FILES {
            conflicts
                .files
                .push(printable(&String::from_utf8_lossy(name), MAX_NAME));
        }
    }
    conflicts
}

/// Removes what an earlier oso left in `scratch`: its runs' directories, which another process
/// id names.
pub(super) fn clear_left(scratch: &Path) {
    let ours = format!("{}-", std::process::id());
    let Ok(entries) = std::fs::read_dir(scratch) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_string_lossy().starts_with(&ours) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// A failure's words, on one line and short.
fn short(error: &GitError) -> String {
    let said = error.to_string();
    let line = said.lines().next().unwrap_or_default();
    printable(line, MAX_NAME)
}

#[cfg(test)]
mod tests {
    use super::{Conflicts, Forecast, conflicted};

    #[test]
    fn merge_tree_s_names_are_read_once_each_and_capped() {
        let out = b"0123abcd\0f\0f\0g\0";
        assert_eq!(
            conflicted(out),
            Conflicts {
                count: 2,
                files: vec!["f".into(), "g".into()]
            }
        );
        assert_eq!(conflicted(b"0123abcd\0"), Conflicts::default());
        let many: Vec<u8> = (0..30)
            .flat_map(|i| format!("file{i}\0").into_bytes())
            .collect();
        let out = [b"tree\0".as_slice(), &many].concat();
        let found = conflicted(&out);
        assert_eq!((found.count, found.files.len()), (30, super::MAX_FILES));
        // A name with a control character is escaped.
        let odd = conflicted(b"tree\0evil\x1b[2J\0");
        assert!(!odd.files[0].contains('\u{1b}'), "{odd:?}");
    }

    #[test]
    fn a_forecast_s_line_says_clean_conflicts_or_why_not() {
        let at = |result| Forecast {
            into: Some("origin/main".into()),
            result,
        };
        assert_eq!(
            at(Ok(Conflicts::default())).line(),
            "merges into \"origin/main\": clean"
        );
        let two = Conflicts {
            count: 5,
            files: ["a", "b", "c", "d", "e"].map(String::from).to_vec(),
        };
        assert_eq!(
            at(Ok(two)).line(),
            "merges into \"origin/main\": conflicts in 5 files: a, b, c and 2 more"
        );
        assert_eq!(
            at(Err("why".into())).line(),
            "merges into \"origin/main\": not known (why)"
        );
        assert_eq!(
            at(Err(super::DRIVER.into())).line(),
            "merges into \"origin/main\": not known (a merge driver is configured; oso runs none)"
        );
        let none = Forecast {
            into: None,
            result: Err("no landing branch".into()),
        };
        assert_eq!(none.line(), "merge forecast: not known (no landing branch)");
    }
}
