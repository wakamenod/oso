//! A space's pull requests (ADR 0243): those whose head branch is the branch of a linked
//! worktree the space holds, kept with their last known state past the worktree's removal, so
//! that the person finds them again. The record is the cache every view draws from; a read only
//! updates it.
//!
//! Must not depend on: threads, the UI, `app` or processes; pure functions over what the
//! worktree jobs read and what the record file (`record`) holds.
//!
//! - **Tied by branch, in a worktree a space holds:** each worktree is in one space only (ADR
//!   0136), so a pull request is in one space. A fork's is never one, and the main checkout's
//!   branch belongs to no space (the app gives none).
//! - **Branch names are reused:** a merged or closed one counts only if it was made after the
//!   worktree was, less [`CLOCK_SLACK`]; an open one always does (a worktree moved into a space
//!   may carry one made before).
//! - **Bounds:** at most [`MAX_PER_SPACE`] a space and [`MAX_ALL`] in all, the oldest merged or
//!   closed going first; an open one is never dropped for room. A title is cut at
//!   [`MAX_TITLE`] characters; it is anyone's words (ADR 0127, Q13), escaped where it is shown.

pub mod record;
pub mod view;

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use super::stored::SpaceId;
use crate::sessions::identity::SessionId;
pub(crate) use crate::vcs::pr::status::PullState;
use crate::vcs::pr::status::PullStatus;

/// The most pull requests a space keeps.
pub const MAX_PER_SPACE: usize = 64;
/// The most pull requests kept in all.
pub const MAX_ALL: usize = 2000;
/// The most characters of a title kept.
pub const MAX_TITLE: usize = 200;
/// The longest branch kept, in bytes, as git allows it.
pub const MAX_BRANCH: usize = 255;
/// The most sessions kept of a pull request.
pub const MAX_SESSIONS: usize = 4;
/// The longest session name kept, in bytes.
pub const MAX_SESSION_NAME: usize = 200;
/// How much earlier than its worktree a merged or closed pull request may be made and still
/// count: clocks differ.
pub const CLOCK_SLACK: Duration = Duration::from_secs(60);
/// The most pull requests read again by number in one read.
pub const MAX_FOLLOWED: usize = 8;

/// A pull request of a space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpacePull {
    pub space: SpaceId,
    /// Its repository on GitHub, `HOST/OWNER/NAME`, as `gh --repo` takes it.
    pub repo: String,
    /// The root of the space's repository it was found in.
    pub root: PathBuf,
    pub number: u64,
    /// Its head branch.
    pub branch: String,
    /// Its title, cut at [`MAX_TITLE`] characters.
    pub title: String,
    pub state: PullState,
    /// When it was made, and merged or closed, in seconds since 1970, when `gh` said.
    pub created: Option<u64>,
    pub ended: Option<u64>,
    /// The worktree it was found in, which may be gone.
    pub worktree: PathBuf,
    /// The sessions that ran there, by id with their name, at most [`MAX_SESSIONS`].
    pub sessions: Vec<(SessionId, String)>,
    /// When it was last read, in ms since 1970.
    pub read: u64,
}

/// A linked worktree a space holds, as the tree listed it, and the sessions in it.
#[derive(Clone, Debug)]
pub struct HeldWorktree {
    pub space: SpaceId,
    /// The root of the space's repository it is a worktree of.
    pub root: PathBuf,
    pub path: PathBuf,
    /// Its branch, without `refs/heads/`.
    pub branch: String,
    /// When it was made, if known.
    pub made: Option<SystemTime>,
    pub sessions: Vec<(SessionId, String)>,
}

/// A pull request as a read found it, before it is tied to a space.
#[derive(Clone, Debug)]
pub struct Found {
    pub number: u64,
    pub branch: String,
    pub title: String,
    pub state: PullState,
    pub created: Option<u64>,
    pub ended: Option<u64>,
}

/// The pull requests of every space, and whether they changed since they were last kept.
#[derive(Debug, Default)]
pub struct SpacePulls {
    items: Vec<SpacePull>,
    unsaved: bool,
}

impl SpacePulls {
    /// The record as the file held it, bounded.
    pub fn recalled(items: Vec<SpacePull>) -> Self {
        let mut pulls = Self {
            items,
            unsaved: false,
        };
        pulls.bound();
        pulls
    }

    /// Every pull request kept.
    #[cfg(test)]
    pub fn all(&self) -> &[SpacePull] {
        &self.items
    }

    /// Space `space`'s pull requests.
    pub fn of_space<'a>(&'a self, space: &'a SpaceId) -> impl Iterator<Item = &'a SpacePull> {
        self.items.iter().filter(move |pull| &pull.space == space)
    }

    /// The line of each worktree's row whose newest pull request is merged or closed, by the
    /// worktree's path: `PR #12 merged`. An open one's line is the tree's own, with its checks;
    /// a worktree whose newest is open has none here.
    pub fn ended_lines(&self) -> HashMap<&Path, String> {
        let mut newest: HashMap<&Path, &SpacePull> = HashMap::new();
        for pull in &self.items {
            let kept = newest.entry(pull.worktree.as_path()).or_insert(pull);
            if (when(pull), pull.number) > (when(kept), kept.number) {
                *kept = pull;
            }
        }
        (newest.into_iter())
            .filter(|(_, pull)| !pull.state.is_open())
            .map(|(path, pull)| (path, format!("PR #{} {}", pull.number, pull.state.word())))
            .collect()
    }

    /// The numbers of the pull requests found in the repository at `root` that the record calls
    /// open, the most recently read first: those a read of its open list follows up when the
    /// list leaves them out.
    pub fn open_numbers(&self, root: &Path) -> Vec<u64> {
        let mut open: Vec<&SpacePull> = (self.items.iter())
            .filter(|pull| pull.root == root && pull.state.is_open())
            .collect();
        open.sort_by_key(|pull| std::cmp::Reverse(pull.read));
        let mut numbers: Vec<u64> = Vec::new();
        for pull in open {
            if !numbers.contains(&pull.number) {
                numbers.push(pull.number);
            }
        }
        numbers
    }

    /// `found`, in `repo`, seen at `now` (ms) in `held`'s branch, if it is that worktree's:
    /// added, or what is kept of it brought up to date. Whether it was.
    pub fn seen(&mut self, repo: &str, found: &Found, held: &HeldWorktree, now: u64) -> bool {
        if found.branch != held.branch || found.branch.len() > MAX_BRANCH {
            return false;
        }
        if !found.state.is_open() && !made_after(found.created, held.made) {
            return false;
        }
        let pull = SpacePull {
            space: held.space.clone(),
            repo: repo.to_owned(),
            root: held.root.clone(),
            number: found.number,
            branch: found.branch.clone(),
            title: cut_title(&found.title),
            state: found.state,
            created: found.created,
            ended: found.ended,
            worktree: held.path.clone(),
            sessions: held_sessions(&held.sessions),
            read: now,
        };
        match self.position(repo, found.number) {
            Some(at) => {
                let kept = &mut self.items[at];
                let created = pull.created.or(kept.created);
                let sessions = if pull.sessions.is_empty() {
                    std::mem::take(&mut kept.sessions)
                } else {
                    pull.sessions.clone()
                };
                *kept = SpacePull {
                    created,
                    sessions,
                    ..pull
                };
            }
            None => self.items.push(pull),
        }
        self.unsaved = true;
        self.bound();
        true
    }

    /// What `gh` said of `repo`'s pull request by number, at `now` (ms): its state, title and
    /// times. One whose head is now a fork's or another branch is no longer the space's.
    pub fn status(&mut self, repo: &str, status: &PullStatus, now: u64) {
        let Some(at) = self.position(repo, status.number) else {
            return;
        };
        if status.cross || status.branch != self.items[at].branch {
            self.items.remove(at);
        } else {
            let kept = &mut self.items[at];
            kept.state = status.state;
            kept.title = cut_title(&status.title);
            kept.created = status.created.or(kept.created);
            kept.ended = status.ended;
            kept.read = now;
        }
        self.unsaved = true;
    }

    /// The sessions of the pull requests found in `worktree` are now `sessions`, when some are:
    /// a rename shows in the record while the session is known.
    pub fn name_sessions(&mut self, worktree: &Path, sessions: &[(SessionId, String)]) {
        if sessions.is_empty() {
            return;
        }
        let sessions = held_sessions(sessions);
        for pull in self.items.iter_mut().filter(|p| p.worktree == worktree) {
            if pull.sessions != sessions {
                pull.sessions.clone_from(&sessions);
                self.unsaved = true;
            }
        }
    }

    /// The record to keep, once, if it changed since it was last taken.
    pub fn take_unsaved(&mut self) -> Option<Vec<SpacePull>> {
        std::mem::take(&mut self.unsaved).then(|| self.items.clone())
    }

    fn position(&self, repo: &str, number: u64) -> Option<usize> {
        (self.items.iter()).position(|pull| pull.repo == repo && pull.number == number)
    }

    /// Drops the oldest merged or closed pull requests past [`MAX_PER_SPACE`] a space and
    /// [`MAX_ALL`] in all.
    fn bound(&mut self) {
        let mut spaces: Vec<SpaceId> = self.items.iter().map(|p| p.space.clone()).collect();
        spaces.sort();
        spaces.dedup();
        for space in spaces {
            let count = self.of_space(&space).count();
            self.drop_oldest_ended(count.saturating_sub(MAX_PER_SPACE), Some(&space));
        }
        let over = self.items.len().saturating_sub(MAX_ALL);
        self.drop_oldest_ended(over, None);
    }

    /// Drops `count` of the merged or closed pull requests, of `space` or of any, the oldest
    /// first.
    fn drop_oldest_ended(&mut self, count: usize, space: Option<&SpaceId>) {
        if count == 0 {
            return;
        }
        let mut ended: Vec<(u64, u64, usize)> = (self.items.iter().enumerate())
            .filter(|(_, pull)| !pull.state.is_open() && space.is_none_or(|s| &pull.space == s))
            .map(|(at, pull)| (pull.ended.unwrap_or(0), pull.read, at))
            .collect();
        ended.sort_unstable();
        let mut gone: Vec<usize> = ended.iter().take(count).map(|(_, _, at)| *at).collect();
        gone.sort_unstable_by(|a, b| b.cmp(a));
        for at in gone {
            self.items.remove(at);
        }
        self.unsaved = true;
    }
}

/// Whether shell command `command` runs `gh pr create`: a part of it, split at `&&`, `||`, `;`,
/// `|` and line breaks (and a lone `&`), whose first three words are `gh pr create`. The command
/// is an agent's words: it only starts a read, which the once-a-minute limit bounds (ADR 0243).
pub fn runs_pr_create(command: &str) -> bool {
    command.split(['\n', '\r', ';', '|', '&']).any(|part| {
        let mut words = part.split_whitespace();
        [words.next(), words.next(), words.next()] == [Some("gh"), Some("pr"), Some("create")]
    })
}

/// When `pull` was last heard of, in seconds since 1970: merged or closed, else made, else read.
fn when(pull: &SpacePull) -> u64 {
    pull.ended.or(pull.created).unwrap_or(pull.read / 1000)
}

/// The order pull requests are shown and chosen in: open ones first, then the newest, then the
/// highest number.
pub fn shown_order(pull: &SpacePull) -> (bool, Reverse<u64>, Reverse<u64>) {
    (
        !pull.state.is_open(),
        Reverse(when(pull)),
        Reverse(pull.number),
    )
}

/// The pull request of `pulls` a key of a row acts on: the open one, else the newest
/// (ADR 0243, Q3).
pub fn first_of<'a>(pulls: impl Iterator<Item = &'a SpacePull>) -> Option<&'a SpacePull> {
    pulls.min_by_key(|pull| shown_order(pull))
}

/// Which of `open`, the numbers the record calls open, a read whose open list holds `listed`
/// reads again: at most [`MAX_FOLLOWED`], in `open`'s order.
pub fn to_follow(open: &[u64], listed: &[u64]) -> Vec<u64> {
    (open.iter().copied())
        .filter(|number| !listed.contains(number))
        .take(MAX_FOLLOWED)
        .collect()
}

/// Whether a pull request made at `created` (seconds) was made after a worktree made at
/// `made`, less [`CLOCK_SLACK`]; with either not known, it counts.
pub fn made_after(created: Option<u64>, made: Option<SystemTime>) -> bool {
    let (Some(created), Some(made)) = (created, made) else {
        return true;
    };
    let made = made
        .checked_sub(CLOCK_SLACK)
        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |at| at.as_secs());
    created >= made
}

/// `title` cut at [`MAX_TITLE`] characters.
pub fn cut_title(title: &str) -> String {
    title.chars().take(MAX_TITLE).collect()
}

/// At most [`MAX_SESSIONS`] of `sessions`, each name cut at [`MAX_SESSION_NAME`] bytes.
fn held_sessions(sessions: &[(SessionId, String)]) -> Vec<(SessionId, String)> {
    (sessions.iter().take(MAX_SESSIONS))
        .map(|(id, name)| {
            (
                id.clone(),
                super::stored::cut_bytes(name, MAX_SESSION_NAME).to_owned(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
