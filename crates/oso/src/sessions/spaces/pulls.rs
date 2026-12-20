//! A space's pull requests (ADR 0243): those whose head branch is the branch of a linked
//! worktree the space holds, or that were pushed from one under another name (`found`), kept
//! with their last known state past the worktree's removal, so that the person finds them again.
//! The record is the cache every view draws from; a read only updates it.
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
//! - **Landed** (ADR 0275): a merged one is judged again, at most [`MAX_JUDGED`] a read, until
//!   its work is in a landing branch; once landed it stays so. Its base, head and merge commit
//!   are kept for the judgment, and when it was last judged, so that a row says how old the
//!   judgment is.

mod found;
mod hand;
pub mod named;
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
pub use hand::{ADDS_AN_HOUR, AddRate, Added, for_agent};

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
/// The most merged pull requests judged landed or not in one read.
pub const MAX_JUDGED: usize = 8;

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
    /// The branch it is into, and its head and merge commits, as `gh` last gave them.
    pub base: Option<String>,
    pub head: Option<String>,
    pub merge: Option<String>,
    /// When oso first found its work in a landing branch, in seconds since 1970 (ADR 0275).
    pub landed: Option<u64>,
    /// When it was last judged landed or not, in ms since 1970.
    pub judged: Option<u64>,
    /// Whether it was added by hand, by the person's `+` in `*pulls*` or an orchestrator's
    /// `space_pull_add` (ADR 0275): its `worktree` is then its repository's root.
    pub by_hand: bool,
}

impl SpacePull {
    /// Its state's word: `landed` once its work is in a landing branch, else what `gh` said.
    pub fn word(&self) -> &'static str {
        if self.landed.is_some() {
            "landed"
        } else {
            self.state.word()
        }
    }

    /// Whether it is merged and judged not landed.
    pub fn short_of_landing(&self) -> bool {
        self.state == PullState::Merged && self.landed.is_none() && self.judged.is_some()
    }
}

/// A merged pull request of the record to judge landed or not (ADR 0275), with what the record
/// knows of it: a read asks `gh` again for one whose base or head it does not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToJudge {
    pub number: u64,
    pub base: Option<String>,
    pub head: Option<String>,
    pub merge: Option<String>,
}

/// What a read of a repository's pull requests asks for besides its open list (ADR 0243, ADR
/// 0275): the numbers the record calls open, to follow up, and its merged ones not known to
/// have landed, to judge; and the worktrees the open spaces hold, the space in front's first,
/// whose pull requests' checks are read first; and those of them the record knows no open one of,
/// for which a list cut short is read further.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadAsked {
    pub held: Vec<PathBuf>,
    pub lacking: Vec<PathBuf>,
    pub open: Vec<u64>,
    pub merged: Vec<ToJudge>,
}

impl ReadAsked {
    /// The numbers a read asks `gh` for by number: those of `open` the open list, `listed`,
    /// left out, then the merged ones whose base or head the record does not know, at most
    /// [`MAX_FOLLOWED`] of each.
    pub fn followed(&self, listed: &[u64]) -> Vec<u64> {
        let mut numbers = to_follow(&self.open, listed);
        let unknown = (self.merged.iter())
            .filter(|merged| merged.base.is_none() || merged.head.is_none())
            .map(|merged| merged.number)
            .filter(|number| !numbers.contains(number))
            .take(MAX_FOLLOWED)
            .collect::<Vec<_>>();
        numbers.extend(unknown);
        numbers
    }

    /// What a read judges, once `statuses` are read: each merged pull request whose base and
    /// head are known, by what `gh` said now, else by what the record knew; those the read
    /// found merged first. At most [`MAX_JUDGED`].
    pub fn to_judge(&self, statuses: &[(u64, Result<PullStatus, String>)]) -> Vec<ToJudge> {
        let now = (statuses.iter())
            .filter_map(|(_, status)| status.as_ref().ok())
            .filter(|status| status.state == PullState::Merged)
            .map(|status| ToJudge {
                number: status.number,
                base: status.base.clone(),
                head: status.head.clone(),
                merge: status.merge.clone(),
            });
        let mut judged: Vec<ToJudge> = Vec::new();
        for one in now.chain(self.merged.iter().cloned()) {
            let known = one.base.is_some() && one.head.is_some();
            if known && judged.len() < MAX_JUDGED && !judged.iter().any(|j| j.number == one.number)
            {
                judged.push(one);
            }
        }
        judged
    }
}

/// What a read of a repository found of one merged pull request: whether it landed, and the
/// base, head and merge commit it was judged by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged {
    pub number: u64,
    pub landed: bool,
    pub base: String,
    pub head: String,
    pub merge: Option<String>,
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
    /// Merged, as a worktree's merged test judged it: whether it landed, and by what.
    pub judged: Option<Judged>,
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
    /// worktree's path: `PR #12 landed`, `PR #12 merged into develop, not landed`, `PR #12
    /// merged` while not judged, `PR #12 closed`. An open one's line is the tree's own, with its
    /// checks; a worktree whose newest is open has none here.
    pub fn ended_lines(&self) -> HashMap<&Path, String> {
        let mut newest: HashMap<&Path, &SpacePull> = HashMap::new();
        for pull in self.items.iter().filter(|pull| !pull.by_hand) {
            let kept = newest.entry(pull.worktree.as_path()).or_insert(pull);
            if (when(pull), pull.number) > (when(kept), kept.number) {
                *kept = pull;
            }
        }
        (newest.into_iter())
            .filter(|(_, pull)| !pull.state.is_open())
            .map(|(path, pull)| (path, format!("PR #{} {}", pull.number, state_words(pull))))
            .collect()
    }

    /// The merged pull requests of the repository at `root` not known to have landed, at most
    /// [`MAX_JUDGED`], those judged longest ago first, then the newest.
    pub fn to_judge(&self, root: &Path) -> Vec<ToJudge> {
        let mut merged: Vec<&SpacePull> = (self.items.iter())
            .filter(|pull| pull.root == root && pull.state == PullState::Merged)
            .filter(|pull| pull.landed.is_none())
            .collect();
        merged.sort_by_key(|pull| (pull.judged, Reverse(when(pull)), Reverse(pull.number)));
        let mut asked: Vec<ToJudge> = Vec::new();
        for pull in merged {
            if asked.len() == MAX_JUDGED {
                break;
            }
            if !asked.iter().any(|one| one.number == pull.number) {
                asked.push(ToJudge {
                    number: pull.number,
                    base: pull.base.clone(),
                    head: pull.head.clone(),
                    merge: pull.merge.clone(),
                });
            }
        }
        asked
    }

    /// What a read of `repo` judged of its merged pull request, at `now` (ms): once landed,
    /// it stays landed.
    pub fn judged(&mut self, repo: &str, judged: &Judged, now: u64) {
        let Some(at) = self.position(repo, judged.number) else {
            return;
        };
        let kept = &mut self.items[at];
        if kept.state != PullState::Merged {
            return;
        }
        take_judged(kept, judged, now);
        self.unsaved = true;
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
        self.take(repo, found, held, now);
        true
    }

    /// `found` is `held`'s: added, or what is kept of it brought up to date.
    fn take(&mut self, repo: &str, found: &Found, held: &HeldWorktree, now: u64) {
        if found.branch.len() > MAX_BRANCH {
            return;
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
            base: None,
            head: None,
            merge: None,
            landed: None,
            judged: None,
            by_hand: false,
        };
        let at = match self.position(repo, found.number) {
            Some(at) => {
                let kept = &mut self.items[at];
                let created = pull.created.or(kept.created);
                let sessions = if pull.sessions.is_empty() {
                    std::mem::take(&mut kept.sessions)
                } else {
                    pull.sessions.clone()
                };
                let landing = (kept.state == pull.state).then(|| {
                    let kept = &*kept;
                    (
                        kept.base.clone(),
                        kept.head.clone(),
                        kept.merge.clone(),
                        kept.landed,
                        kept.judged,
                    )
                });
                let (base, head, merge, landed, judged) = landing.unwrap_or_default();
                *kept = SpacePull {
                    created,
                    sessions,
                    base,
                    head,
                    merge,
                    landed,
                    judged,
                    ..pull
                };
                at
            }
            None => {
                self.items.push(pull);
                self.items.len() - 1
            }
        };
        if let Some(judged) = &found.judged
            && found.state == PullState::Merged
        {
            take_judged(&mut self.items[at], judged, now);
        }
        self.unsaved = true;
        self.bound();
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
            if status.base.is_some() {
                kept.base.clone_from(&status.base);
            }
            if status.head.is_some() {
                kept.head.clone_from(&status.head);
            }
            if status.merge.is_some() {
                kept.merge.clone_from(&status.merge);
            }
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

/// What `judged` found of `kept`, at `now` (ms): its base and commits, and that it landed, if
/// it did, then; a judgment never takes a landed one back.
fn take_judged(kept: &mut SpacePull, judged: &Judged, now: u64) {
    kept.base = Some(judged.base.clone());
    kept.head = Some(judged.head.clone());
    if judged.merge.is_some() {
        kept.merge.clone_from(&judged.merge);
    }
    if judged.landed && kept.landed.is_none() {
        kept.landed = Some(now / 1000);
    }
    kept.judged = Some(now);
}

/// A merged or closed pull request's state on a row: `landed`, `merged into develop, not
/// landed` once judged so, else `gh`'s word.
pub fn state_words(pull: &SpacePull) -> String {
    match &pull.base {
        Some(base) if pull.short_of_landing() => format!("merged into {base}, not landed"),
        _ => pull.word().to_owned(),
    }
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
