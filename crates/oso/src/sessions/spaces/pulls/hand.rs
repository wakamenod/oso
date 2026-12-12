//! Pull requests added to a space's record by hand (ADR 0275, section 2): the one that carries
//! an integration branch into a landing branch, or one in a repository of the space where it
//! holds no worktree. The person's `+` in `*pulls*` adds one, and so does a space's orchestrator's
//! `space_pull_add`; the person's `D` forgets one, and no tool does.
//!
//! Must not depend on: threads, the UI, `app` or processes; what `gh pr view` said is given.
//!
//! - One added is kept as one found: read again by number while open, judged landed once merged,
//!   counted toward the space's finish. Its `worktree` is its repository's root, and no row of
//!   `*Spaces*` shows it.
//! - A pull request is in one space only, and one whose head is a fork's is no space's.
//! - An agent adds at most [`ADDS_AN_HOUR`] an hour.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::time::{Duration, Instant};

use super::{MAX_BRANCH, MAX_PER_SPACE, PullState, SpacePull, SpacePulls, cut_title};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::stored::{SpaceId, same};
use crate::vcs::pr::status::PullStatus;

/// The most pull requests a session adds with `space_pull_add` in [`WINDOW`].
pub const ADDS_AN_HOUR: usize = 10;
/// The window [`ADDS_AN_HOUR`] counts in.
const WINDOW: Duration = Duration::from_secs(3600);

/// What an add did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Added {
    /// It is in the record now.
    New,
    /// The space's record held it already, and holds it still.
    Already,
}

impl SpacePulls {
    /// `status`, read by number from `repo` (`HOST/OWNER/NAME`), the repository at `root`, added
    /// by hand to `space`'s pull requests at `now` (ms).
    ///
    /// # Errors
    ///
    /// Why it is not: its head is a fork's, its branch is no plain one, another space holds it,
    /// or the space keeps [`MAX_PER_SPACE`] newer than it.
    pub fn add_by_hand(
        &mut self,
        space: &SpaceId,
        (repo, root): (&str, &Path),
        status: &PullStatus,
        now: u64,
    ) -> Result<Added, String> {
        let number = status.number;
        if let Some(at) = self.position(repo, number) {
            return if &self.items[at].space == space {
                Ok(Added::Already)
            } else {
                Err(format!("PR #{number} is another space's"))
            };
        }
        if status.cross {
            return Err(format!(
                "PR #{number}'s head is a fork's branch: a space waits only on its own repository's"
            ));
        }
        let branch = &status.branch;
        if branch.is_empty() || branch.len() > MAX_BRANCH || !crate::git::plain_branch(branch) {
            return Err(format!("PR #{number}'s head branch cannot be kept"));
        }
        let open = self.of_space(space).filter(|p| p.state.is_open()).count();
        if open >= MAX_PER_SPACE {
            return Err(format!(
                "the space keeps {MAX_PER_SPACE} open pull requests already"
            ));
        }
        self.items.push(SpacePull {
            space: space.clone(),
            repo: repo.to_owned(),
            root: root.to_owned(),
            number,
            branch: branch.clone(),
            title: cut_title(&status.title),
            state: status.state,
            created: status.created,
            ended: status.ended,
            worktree: root.to_owned(),
            sessions: Vec::new(),
            read: now,
            base: status.base.clone(),
            head: status.head.clone(),
            merge: status.merge.clone(),
            landed: None,
            judged: None,
            by_hand: true,
        });
        self.unsaved = true;
        self.bound();
        if self.position(repo, number).is_none() {
            return Err(format!(
                "the space keeps {MAX_PER_SPACE} pull requests, each newer than PR #{number}"
            ));
        }
        Ok(Added::New)
    }

    /// Forgets `space`'s pull request `number` of `repo`, the person's `D`: what was kept of it,
    /// if it was. One found from a worktree's branch comes back at the next read.
    pub fn forget(&mut self, space: &SpaceId, repo: &str, number: u64) -> Option<SpacePull> {
        let at = self.position(repo, number)?;
        if &self.items[at].space != space {
            return None;
        }
        self.unsaved = true;
        Some(self.items.remove(at))
    }

    /// Forgets every pull request of `space`, deleted (ADR 0275): how many were kept.
    pub fn forget_space(&mut self, space: &SpaceId) -> usize {
        let before = self.items.len();
        self.items.retain(|pull| &pull.space != space);
        let gone = before - self.items.len();
        self.unsaved |= gone > 0;
        gone
    }

    /// Gives every pull request found in the worktree at `worktree` to space `to`, the
    /// worktree's move there (ADR 0275, step 9): how many; past [`MAX_PER_SPACE`], the oldest
    /// ended go first, an open one never.
    pub fn move_worktree(&mut self, worktree: &Path, to: &SpaceId) -> usize {
        let mut moved = 0;
        for pull in &mut self.items {
            if same(&pull.worktree, worktree) && &pull.space != to {
                pull.space = to.clone();
                moved += 1;
            }
        }
        if moved > 0 {
            self.unsaved = true;
            self.bound();
        }
        moved
    }

    /// The space whose record holds pull request `number` of `repo`, if one does.
    pub fn space_of(&self, repo: &str, number: u64) -> Option<SpaceId> {
        let at = self.position(repo, number)?;
        Some(self.items[at].space.clone())
    }

    /// `space`'s pull request `number` of `repo`, if the record holds it.
    pub fn of_space_numbered(
        &self,
        space: &SpaceId,
        repo: &str,
        number: u64,
    ) -> Option<&SpacePull> {
        let at = self.position(repo, number)?;
        Some(&self.items[at]).filter(|pull| &pull.space == space)
    }
}

/// What an agent reads of a pull request (ADR 0275, Q3): its state word is `open` for a draft
/// too, and `landed` is `null` while a merged one is not judged yet.
pub fn for_agent(pull: &SpacePull) -> serde_json::Value {
    let state = match pull.state {
        PullState::Open | PullState::Draft => "open",
        PullState::Merged => "merged",
        PullState::Closed => "closed",
    };
    let landed = match (pull.landed, pull.state) {
        (Some(_), _) => Some(true),
        (None, PullState::Merged) if pull.judged.is_none() => None,
        (None, _) => Some(false),
    };
    serde_json::json!({
        "repo": pull.repo,
        "number": pull.number,
        "branch": crate::git::printable(&pull.branch, MAX_BRANCH),
        "state": state,
        "base": pull.base.as_deref().map(|base| crate::git::printable(base, MAX_BRANCH)),
        "landed": landed,
        "added_by_hand": pull.by_hand,
    })
}

/// How many pull requests each session added with `space_pull_add` in the last hour. Memory
/// only: a restart forgets it.
#[derive(Debug, Default)]
pub struct AddRate {
    by: HashMap<SessionId, VecDeque<Instant>>,
}

impl AddRate {
    /// How long `session` waits before it may add again at `now`, if it added
    /// [`ADDS_AN_HOUR`] within the hour.
    pub fn wait(&self, session: &SessionId, now: Instant) -> Option<Duration> {
        let added = self.by.get(session)?;
        let within: Vec<&Instant> = (added.iter())
            .filter(|at| now.saturating_duration_since(**at) < WINDOW)
            .collect();
        if within.len() < ADDS_AN_HOUR {
            return None;
        }
        let oldest = within.first()?;
        Some(WINDOW.saturating_sub(now.saturating_duration_since(**oldest)))
    }

    /// `session` asked to add one at `now`.
    pub fn added(&mut self, session: &SessionId, now: Instant) {
        let added = self.by.entry(session.clone()).or_default();
        while (added.front()).is_some_and(|at| now.saturating_duration_since(*at) >= WINDOW)
            || added.len() >= ADDS_AN_HOUR
        {
            added.pop_front();
        }
        added.push_back(now);
    }
}

/// What the person typed at `+`'s prompt: `NUMBER`, or `REPO#NUMBER` naming a repository of the
/// space by its name. `None` for anything else.
pub fn parse_added(text: &str) -> Option<(Option<&str>, u64)> {
    let text = text.trim();
    let (repo, number) = match text.rsplit_once('#') {
        Some((repo, number)) => (Some(repo.trim()).filter(|repo| !repo.is_empty()), number),
        None => (None, text),
    };
    let number = number
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|n| (1..=MAX_NUMBER).contains(n))?;
    Some((repo, number))
}

/// The largest pull request number taken, as `space_pull_add`'s schema says.
const MAX_NUMBER: u64 = 999_999_999;

#[cfg(test)]
mod tests;
