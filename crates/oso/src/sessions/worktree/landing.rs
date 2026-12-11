//! Where work lands (ADR 0275, section 1): the landing branches `[git] landing` and
//! `[[git.repository]]` name for a repository, and the bounded fetch of its main lines that
//! keeps the remote refs a landed judgment reads fresh.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; the fetch runs on a worktree job's
//! thread and waits for git.
//!
//! - **Landing branches:** a repository's `[[git.repository]]` list, matched by its main
//!   checkout's path, else `[git] landing`, else `main` and `master` and, for a remote with
//!   neither, the branch its `HEAD` names ([`super::facts`] reads them).
//! - **The fetch** asks each remote that has a main line for its main lines and landing
//!   branches only, each into its own `refs/remotes/R/B`: `--no-tags`, no submodules, no
//!   `FETCH_HEAD`, no gc or commit graph, with the empty hooks directory every worktree job's
//!   git has, no controlling terminal, `GIT_TERMINAL_PROMPT=0`, and [`FETCH_LIMIT`]. It runs
//!   only in a trusted repository (the jobs check), at most once a [`Due`] per repository, and
//!   never prunes or writes a local branch. A failure keeps the refs as they were and is said.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::git::Repo;
use crate::git::GitError;

/// The landing branches when nothing is set, before the remote's `HEAD`.
pub const DEFAULT_LANDING: [&str; 2] = ["main", "master"];
/// How long one fetch may take before it is stopped.
pub const FETCH_LIMIT: Duration = Duration::from_secs(30);
/// The most bytes of what a failed fetch said that are kept.
const MAX_SAID: usize = 4 * 1024;
/// The most refspecs one fetch asks for.
const MAX_REFSPECS: usize = 64;

/// The landing settings as a job reads them, `~/` expanded (the app makes them from `[git]`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Landing {
    /// `[git] landing`, `None` when it is not set.
    pub default: Option<Vec<String>>,
    /// Each `[[git.repository]]`'s root and its landing branches.
    pub repositories: Vec<(PathBuf, Vec<String>)>,
}

impl Landing {
    /// The landing branches set for the repository whose main checkout is `main`, `None` when
    /// none are: then [`DEFAULT_LANDING`] and the remote's `HEAD` hold. It reads the disk, to
    /// tell a root written another way.
    pub fn for_repo(&self, main: &Path) -> Option<Vec<String>> {
        (self.repositories.iter())
            .find(|(root, _)| oso_core::project::same_place(root, main))
            .map(|(_, landing)| landing.clone())
            .or_else(|| self.default.clone())
    }
}

/// How soon a repository may be fetched again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// The person asked (`g`, a listing they opened): once a minute.
    Person,
    /// An agent's listing, or a removal that found work merged but not landed: once in five
    /// minutes.
    Background,
}

impl Due {
    fn every(self) -> Duration {
        match self {
            Self::Person => Duration::from_secs(60),
            Self::Background => Duration::from_secs(300),
        }
    }
}

/// When each repository was last fetched, by its main checkout, shared by every job.
#[derive(Clone, Debug, Default)]
pub struct Fetches(Arc<Mutex<HashMap<PathBuf, Instant>>>);

impl Fetches {
    /// Whether the repository at `main` may be fetched now for `due`; if so it counts as
    /// fetched from now, so that two jobs do not both fetch it.
    pub fn take(&self, main: &Path, due: Due) -> bool {
        let mut last = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        match last.get(main) {
            Some(at) if now.duration_since(*at) < due.every() => false,
            _ => {
                last.insert(main.to_owned(), now);
                true
            }
        }
    }
}

/// What one remote is fetched for: its name and the branches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub remote: String,
    pub branches: Vec<String>,
}

impl Wanted {
    /// The refspecs, each branch into its own remote-tracking ref, forced as a fetch forces
    /// one; branches a refspec cannot carry as they are left out.
    fn refspecs(&self) -> Vec<String> {
        (self.branches.iter())
            .filter(|branch| plain_branch(branch))
            .take(MAX_REFSPECS)
            .map(|branch| format!("+refs/heads/{branch}:refs/remotes/{}/{branch}", self.remote))
            .collect()
    }
}

/// The arguments of the fetch of `wanted`.
pub fn fetch_words(wanted: &Wanted) -> Vec<String> {
    let words = [
        "fetch",
        "--no-tags",
        "--recurse-submodules=no",
        "--no-auto-gc",
        "--no-write-commit-graph",
        "--no-write-fetch-head",
        "--quiet",
        "--",
    ];
    let mut words: Vec<String> = words.map(str::to_owned).to_vec();
    words.push(wanted.remote.clone());
    words.extend(wanted.refspecs());
    words
}

/// Fetches each of `wanted` in `repo`, one remote after another, each within
/// [`FETCH_LIMIT`]; why the first that failed did, if one did.
pub fn fetch(repo: &Repo, wanted: &[Wanted]) -> Result<(), String> {
    let mut failed = None;
    for one in wanted {
        if one.refspecs().is_empty() || !plain_remote(&one.remote) {
            continue;
        }
        if let Err(why) = fetch_one(repo, one) {
            log::info!("a landed judgment's fetch failed: {why}");
            failed.get_or_insert(why);
        }
    }
    failed.map_or(Ok(()), Err)
}

/// Fetches `wanted` within [`FETCH_LIMIT`].
fn fetch_one(repo: &Repo, wanted: &Wanted) -> Result<(), String> {
    let words = fetch_words(wanted);
    let args: Vec<&OsStr> = words.iter().map(OsStr::new).collect();
    let started = Instant::now();
    let mut said: Vec<u8> = Vec::new();
    let status = repo.git().for_fetch().run_long_with(
        &args,
        &[],
        None,
        &|| started.elapsed() > FETCH_LIMIT,
        &mut |piece| {
            if let Some(piece) = piece {
                let room = MAX_SAID.saturating_sub(said.len()).min(piece.len());
                said.extend_from_slice(&piece[..room]);
            }
        },
    );
    let remote = crate::sessions::tools::quoted(&wanted.remote);
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err(format!(
            "git fetch from {remote} failed: {}",
            last_line(&said)
        )),
        Err(GitError::Stopped) => Err(format!(
            "git fetch from {remote} took over {} s",
            FETCH_LIMIT.as_secs()
        )),
        Err(e) => Err(format!(
            "git fetch from {remote} failed: {}",
            super::git::said(&e)
        )),
    }
}

/// The last line git wrote, escaped and cut, never a `remote:` line, which is the server's.
fn last_line(said: &[u8]) -> String {
    let said = String::from_utf8_lossy(said);
    (said.lines().rev())
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("remote:"))
        .map_or_else(
            || "git gave no reason".to_owned(),
            |line| crate::git::printable(line, 200),
        )
}

/// Whether `name` is a branch name a fetch's refspec can carry as it is: letters, digits and
/// `-._/`, no empty, dotted or `.lock` part, no `..`, not starting with `-`, at most 255 bytes.
pub fn plain_branch(name: &str) -> bool {
    let chars = (name.bytes()).all(|b| b.is_ascii_alphanumeric() || b"-._/".contains(&b));
    chars
        && !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('-')
        && !name.contains("..")
        && name.split('/').all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && !part.ends_with('.')
                && !part.ends_with(".lock")
        })
}

/// Whether `remote` is a remote name a fetch can take as its first word: not an option, no
/// control character.
fn plain_remote(remote: &str) -> bool {
    !remote.is_empty()
        && !remote.starts_with('-')
        && remote.bytes().all(|b| b.is_ascii_graphic())
        && remote.len() <= 255
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Due, Fetches, Landing, Wanted, fetch_words, last_line};

    #[test]
    fn a_repository_s_own_landing_comes_before_the_default() {
        let service = PathBuf::from("/src/service");
        let landing = Landing {
            default: Some(vec!["main".into()]),
            repositories: vec![(service.clone(), vec!["production".into()])],
        };
        assert_eq!(landing.for_repo(&service), Some(vec!["production".into()]));
        let other = Path::new("/src/other");
        assert_eq!(landing.for_repo(other), Some(vec!["main".into()]));
        assert_eq!(Landing::default().for_repo(other), None);
    }

    #[test]
    fn a_fetch_asks_for_the_branches_wanted_only_each_into_its_own_ref() {
        let wanted = Wanted {
            remote: "origin".into(),
            branches: vec!["main".into(), "develop".into(), "a:b".into()],
        };
        let words = fetch_words(&wanted);
        let at = words.iter().position(|w| w == "--").expect("--");
        assert_eq!(
            &words[at + 1..],
            [
                "origin",
                "+refs/heads/main:refs/remotes/origin/main",
                "+refs/heads/develop:refs/remotes/origin/develop",
            ]
        );
        for word in [
            "--no-tags",
            "--no-write-fetch-head",
            "--recurse-submodules=no",
        ] {
            assert!(words[..at].iter().any(|w| w == word), "{word}");
        }
        assert!(!words.iter().any(|w| w == "--prune"));
    }

    #[test]
    fn a_repository_is_fetched_at_most_once_a_while() {
        let fetches = Fetches::default();
        let main = Path::new("/r");
        assert!(fetches.take(main, Due::Background));
        assert!(!fetches.take(main, Due::Background));
        assert!(!fetches.take(main, Due::Person));
        assert!(fetches.take(Path::new("/s"), Due::Person));
    }

    #[test]
    fn a_failure_says_git_s_last_line_never_the_server_s() {
        let said = b"fatal: could not read from remote repository\nremote: buy now\n";
        assert_eq!(
            last_line(said),
            "fatal: could not read from remote repository"
        );
        assert_eq!(last_line(b"remote: only\n"), "git gave no reason");
    }
}
