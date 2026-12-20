//! A space's pull requests in the app (ADR 0243): what the tree's reads and the merged tests
//! find goes into the spaces' record, tied to the linked worktrees spaces hold, as git last
//! listed them, and to the sessions that run there.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Nothing here runs anything: the jobs ran `gh`, and the worker keeps the record.

mod list;
mod row;

use std::path::{Path, PathBuf};

use oso_core::project::same_place;

use crate::app::App;
use crate::app::draw::edges::PullsShown;
use crate::app::sessions::watch::Watch;
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::pulls::{
    Found, HeldWorktree, Judged, PullState, SpacePull, SpacePulls,
};
use crate::sessions::spaces::stored::now_ms;
use crate::sessions::worktree::git::{MergedPr, OpenPull};
use crate::sessions::worktree::jobs::{TreeFollowed, TreeRead};

use crate::vcs::pr::Counts;
use crate::vcs::pr::status::PullChecks;
pub(in crate::app) use list::{Asker, PullAdds, PullsList};

impl Watch {
    /// The spaces' pull requests.
    pub(in crate::app) fn pulls(&self) -> &SpacePulls {
        &self.pulls
    }

    /// The spaces' pull requests, to take what changed to keep.
    pub(in crate::app) fn pulls_mut(&mut self) -> &mut SpacePulls {
        &mut self.pulls
    }

    /// What their list shows, while its float is open, for its edge and its bar.
    pub(in crate::app) fn pulls_shown(&self) -> Option<PullsShown> {
        self.pulls_list.as_ref().map(PullsList::shown)
    }
}

impl App {
    /// The spaces' pull requests an earlier oso kept.
    pub(in crate::app) fn recall_pulls(&mut self, items: Vec<SpacePull>) {
        self.watch.pulls = SpacePulls::recalled(items);
    }

    /// What a tree's read of the repository at `root` first found: each open pull request of a
    /// worktree a space holds, by its branch's name or by what git says was pushed, goes into the
    /// record, and the sessions' names there are brought up to date.
    pub(super) fn record_tree_read(&mut self, root: &Path, read: &TreeRead) {
        let now = now_ms();
        let held = self.held_in_spaces(root);
        for open in &read.open {
            let found = Found {
                number: open.number,
                branch: open.branch.clone(),
                title: open.title.clone(),
                state: if open.draft {
                    PullState::Draft
                } else {
                    PullState::Open
                },
                created: None,
                ended: None,
                judged: None,
            };
            let tie = read.ties.iter().find(|tie| tie.number == open.number);
            let may_be = tie.map_or(&[][..], |tie| &tie.worktrees);
            (self.watch.pulls).listed((&read.repo, &found), &held, may_be, now);
        }
        for worktree in &held {
            (self.watch.pulls).name_sessions(&worktree.path, &worktree.sessions);
        }
    }

    /// The reviews and checks of the open pull requests of the repository at `root` came: each
    /// of `lines` shows on its row, and the others show none (ADR 0243, as amended).
    pub(in crate::app) fn tree_checks(&mut self, root: &Path, checks: &[PullChecks]) {
        let Some(open) = self.watch.view.pane.pulls.get_mut(root) else {
            return;
        };
        take_checks(open, checks);
        self.lay_out_pulls_list();
        self.watch.stale = true;
    }

    /// What a tree's read then found of the pull requests the record knows: each followed up
    /// takes its state, and each merged one judged whether it landed.
    pub(in crate::app) fn tree_followed(&mut self, read: &TreeFollowed) {
        let now = now_ms();
        for (number, status) in &read.statuses {
            match status {
                Ok(status) => self.watch.pulls.status(&read.repo, status, now),
                Err(why) => log::info!("pull request #{number} was not read again: {why}"),
            }
        }
        for judged in &read.judged {
            self.watch.pulls.judged(&read.repo, judged, now);
        }
        if let Some(why) = &read.fetch_failed {
            log::info!("the landing branches were not fetched: {why}");
        }
        self.lay_out_pulls_list();
        self.watch.stale = true;
    }

    /// The worktrees the open spaces hold, the space in front's first: whose pull requests'
    /// checks a read asks for first.
    pub(super) fn held_front_first(&self) -> Vec<PathBuf> {
        let front = (self.watch.spaces.current()).and_then(|at| self.watch.spaces.get(at));
        let others = (self.watch.spaces.iter())
            .filter(|space| space.is_open())
            .filter(|space| front.is_none_or(|front| front.id() != space.id()));
        (front.into_iter().chain(others))
            .flat_map(|space| space.stored.worktrees.iter().cloned())
            .collect()
    }

    /// A listing's or a removal's merged test found that `pull`, of `repo`, merged `branch`, the
    /// branch of the worktree at `path`, and whether its work `landed` (ADR 0275): it goes into
    /// the record of the space that holds it.
    pub(in crate::app) fn merged_pull(
        &mut self,
        path: &Path,
        repo: &str,
        branch: &str,
        (pull, landed): (&MergedPr, bool),
    ) {
        let Some(held) = self.held_worktree_at(path, branch) else {
            return;
        };
        let found = Found {
            number: pull.number,
            branch: held.branch.clone(),
            title: pull.title.clone(),
            state: PullState::Merged,
            created: pull.created,
            ended: pull.merged_at,
            judged: Some(Judged {
                number: pull.number,
                landed,
                base: pull.base.clone(),
                head: pull.head.clone(),
                merge: pull.merge.clone(),
            }),
        };
        if self.watch.pulls.seen(repo, &found, &held, now_ms()) {
            // The tree's last read may still list it open: its row says merged at once.
            if let Some(open) = self.watch.view.pane.pulls.get_mut(&held.root) {
                open.retain(|open| open.number != pull.number);
            }
            self.lay_out_pulls_list();
            self.watch.stale = true;
        }
    }

    /// A pull request may have been made at `place`: a native session's `gh pr create` ended
    /// there, or oso's own `N c` (ADR 0243). The repository of the linked worktree a space
    /// holds that `place` is in is read with its pull requests, if a read is due; a place in
    /// none starts no read, nor a main checkout, whose branch belongs to no space.
    pub(in crate::app) fn read_after_pull_create(&mut self, place: &Path) {
        let listed = &self.watch.view.pane.listed;
        let found = listed.iter().find_map(|(root, worktrees)| {
            (worktrees.iter())
                .filter(|worktree| !worktree.primary)
                .find(|worktree| {
                    place.starts_with(&worktree.path) || same_place(&worktree.path, place)
                })
                .map(|worktree| (root.clone(), worktree.path.clone()))
        });
        let Some((root, worktree)) = found else {
            return;
        };
        if (self.watch.spaces.iter()).any(|space| space.stored.holds_worktree(&worktree)) {
            self.relist(&root, true);
        }
    }

    /// The linked worktrees spaces hold among those git last listed of the repository at
    /// `root`, each on a branch.
    fn held_in_spaces(&self, root: &Path) -> Vec<HeldWorktree> {
        let pane = &self.watch.view.pane;
        let Some(listed) = pane.aside.get(root).or_else(|| pane.listed.get(root)) else {
            return Vec::new();
        };
        (listed.iter().filter(|worktree| !worktree.primary))
            .filter_map(|worktree| {
                let branch = branch_name(worktree.branch.as_deref()?)?;
                let space = (self.watch.spaces.iter())
                    .find(|space| space.stored.holds_worktree(&worktree.path))?;
                Some(HeldWorktree {
                    space: space.id().clone(),
                    root: root.to_owned(),
                    path: worktree.path.clone(),
                    branch,
                    made: worktree.made,
                    sessions: self.sessions_named_in(&worktree.path),
                })
            })
            .collect()
    }

    /// The worktree at `path` on `branch`, if a space holds it: its repository's root as git
    /// listed it, else the space's repository it is under.
    fn held_worktree_at(&self, path: &Path, branch: &str) -> Option<HeldWorktree> {
        let space = (self.watch.spaces.iter()).find(|space| space.stored.holds_worktree(path))?;
        let root = self.listed_repository_of(path).or_else(|| {
            (space.stored.members.iter())
                .find(|member| path.starts_with(&member.root))
                .map(|member| member.root.clone())
        })?;
        let made = (self.watch.view.pane.listed.get(&root))
            .and_then(|listed| listed.iter().find(|w| same_place(&w.path, path)))
            .and_then(|worktree| worktree.made);
        Some(HeldWorktree {
            space: space.id().clone(),
            root,
            path: path.to_owned(),
            branch: branch_name(branch)?,
            made,
            sessions: self.sessions_named_in(path),
        })
    }

    /// The hosted sessions whose directory is `path`, by id with their name.
    fn sessions_named_in(&self, path: &Path) -> Vec<(SessionId, String)> {
        (self.hosting.table().iter())
            .filter(|session| same_place(&session.directory, path))
            .map(|session| (session.id.clone(), session.name.clone()))
            .collect()
    }
}

/// `open`, just listed without reviews and checks, shows those `kept` showed of the same pull
/// requests until theirs are read: a row does not lose and gain them at each read.
pub(super) fn keep_checks(open: &mut [OpenPull], kept: &[OpenPull]) {
    for pull in open {
        let same = |old: &&OpenPull| (old.number, old.draft) == (pull.number, pull.draft);
        if let Some(old) = kept.iter().find(same) {
            (pull.review, pull.counts) = (old.review, old.counts);
        }
    }
}

/// Each of `open` takes its review and checks of `checks`, or none.
fn take_checks(open: &mut [OpenPull], checks: &[PullChecks]) {
    for pull in open {
        let read = checks.iter().find(|read| read.number == pull.number);
        pull.draft = read.map_or(pull.draft, |read| read.draft);
        pull.review = read.and_then(|read| read.review);
        pull.counts = read.map_or_else(Counts::default, |read| read.counts);
    }
}

/// A branch as git lists a worktree's, without `refs/heads/`; none for an empty one.
fn branch_name(branch: &str) -> Option<String> {
    let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
    (!branch.is_empty()).then(|| branch.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{keep_checks, take_checks};
    use crate::sessions::worktree::git::OpenPull;
    use crate::vcs::pr::{Counts, Review};

    fn pull(number: u64, draft: bool, review: Option<Review>) -> OpenPull {
        OpenPull {
            number,
            branch: "b".into(),
            head: None,
            title: "t".into(),
            draft,
            review,
            counts: Counts {
                pass: usize::from(review.is_some()),
                ..Counts::default()
            },
        }
    }

    #[test]
    fn a_row_keeps_its_checks_until_theirs_are_read_and_shows_none_if_they_were_not() {
        let approved = Some(Review::Approved);
        let kept = [pull(1, false, approved), pull(2, true, approved)];
        let listed = || [1, 2, 3].map(|number| pull(number, false, None));
        let mut open = listed();
        keep_checks(&mut open, &kept);
        // #2 is no longer a draft: what it showed is of before.
        let [_, two, three] = listed();
        assert_eq!(open, [pull(1, false, approved), two, three]);
        take_checks(&mut open, &[pull(3, true, approved).checks()]);
        let [one, two, _] = listed();
        assert_eq!(open, [one, two, pull(3, true, approved)]);
    }
}
