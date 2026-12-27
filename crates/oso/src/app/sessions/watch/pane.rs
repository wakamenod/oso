//! The tree's spaces in the app (ADR 0136, step 2): each open space, its repositories, and the
//! worktrees `space_rows` chooses for it of each repository's, as git last listed them in a
//! trusted project, or else the worktrees the spaces hold in it; and the closed spaces. A
//! listing is a job on the `oso-sessions-git` threads, asked when a project first shows, on
//! `g`, and when the sessions worker sees the project's `worktrees` directory change.
//!
//! Must not depend on: key presses or how a frame is drawn.
//!
//! Nothing here touches the disk: the worker `stat`s and the jobs run git. A project's trust is
//! found through a buffer of it, a file's or a session's, as worktree sessions find it.

mod mouse;
mod pulls;
mod rows;

use crate::sessions::spaces::pulls::ReadAsked;
use crate::sessions::worktree::git::{OpenPull, pull_line};
use crate::sessions::worktree::jobs::TreeRead;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oso_core::project::ProjectId;

use crate::app::App;
use crate::sessions::list::{ClosedSpace, SpaceInput, SpaceRows, Tree, Worktree, space_rows};
use crate::sessions::worker::Job;
pub(in crate::app) use pulls::Asker as PullAsker;
use pulls::keep_checks;
pub(super) use pulls::{PullAdds, PullsList};

/// What the last read of a repository's pull requests is at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum PullsRead {
    Reading,
    /// It gave nothing, and why.
    Failed(String),
}

/// What the app keeps of the tree's projects.
#[derive(Debug, Default)]
pub(super) struct Pane {
    /// Each project's worktrees as git last listed them, by the project's root.
    listed: HashMap<PathBuf, Vec<Worktree>>,
    /// When each repository's open pull requests were last asked for, and what they were: kept
    /// apart from the listing, so that a listing that reads none keeps them (ADR 0127, 5b-2).
    pulls_read: HashMap<PathBuf, std::time::Instant>,
    pulls: HashMap<PathBuf, Vec<OpenPull>>,
    /// When each repository's last read of pull requests came, in ms since 1970, and why it
    /// gave nothing if it did; and those whose read is under way (ADR 0243).
    pulls_said: HashMap<PathBuf, (u64, Option<String>)>,
    pulls_reading: HashSet<PathBuf>,
    /// Those that gave as many open ones as `gh` was asked for, so that there may be more.
    pulls_full: HashSet<PathBuf>,
    /// Projects whose listing was asked for and has not come.
    asked: HashSet<PathBuf>,
    /// Those of them read for a `*pulls*` list with no trusted project of theirs open, and the
    /// worktrees that such a read listed: they tie pull requests, and the tree shows none of them
    /// (ADR 0243, as amended).
    asked_aside: HashSet<PathBuf>,
    aside: HashMap<PathBuf, Vec<Worktree>>,
    /// The `worktrees` directories the worker watches, as last told.
    watched: Vec<(PathBuf, PathBuf)>,
}

impl App {
    /// What the tree shows besides sessions, as of now: its projects, the worktree in front and
    /// the wall-clock time. Asks for each trusted project's listing that is missing. The held
    /// worktrees and the trusted projects of buffers are gathered once a call, as it runs with
    /// each frame of the spinner.
    pub(super) fn sessions_tree(&mut self) -> Tree {
        let mut roots: Vec<PathBuf> = Vec::new();
        for space in self.watch.spaces.iter().filter(|space| space.is_open()) {
            for member in &space.stored.members {
                if !roots.contains(&member.root) {
                    roots.push(member.root.clone());
                }
            }
        }
        let held = self.held_worktrees();
        let none: Vec<PathBuf> = Vec::new();
        let unlisted = roots
            .iter()
            .any(|root| !self.watch.view.pane.listed.contains_key(root));
        let trusted = if unlisted {
            self.trusted_projects()
        } else {
            HashMap::new()
        };
        let mut all: HashMap<PathBuf, Vec<Worktree>> = HashMap::new();
        for root in &roots {
            let held = held.get(root).unwrap_or(&none);
            self.ask_tree_listing(root, held, &trusted);
            all.insert(root.clone(), self.worktrees_of(root, held));
        }
        self.watch_projects(&roots);
        let spaces = self.tree_spaces(&all);
        let closed = (self.watch.spaces.iter())
            .filter(|space| !space.is_open())
            .map(|space| ClosedSpace {
                id: space.id().clone(),
                name: space.label().to_owned(),
                // Its start alone: a closed space's row shows a few cells of it, on every frame.
                title: crate::sessions::spaces::stored::cut_bytes(
                    &space.stored.description,
                    crate::sessions::spaces::stored::MAX_OLD_TITLE,
                )
                .to_owned(),
                kept: space.stored.worktrees.len(),
            })
            .collect();
        let front_space = (self.watch.spaces.current())
            .and_then(|at| self.watch.spaces.get(at))
            .map(|space| space.id().clone());
        Tree {
            spaces,
            closed,
            front_space,
            wall: Some(SystemTime::now()),
        }
    }

    /// Each open space's repositories with the worktrees it shows of `all`, each repository's
    /// worktrees, as `space_rows` chooses them (ADR 0136, step 2).
    fn tree_spaces(&self, all: &HashMap<PathBuf, Vec<Worktree>>) -> Vec<SpaceRows> {
        // Where each space's sessions are, running or stopped, by the space's place.
        let mut sessions: HashMap<usize, HashSet<PathBuf>> = HashMap::new();
        for session in self.hosting.table().iter().filter(|s| !s.archived) {
            if let Some(at) = self.space_of_session(session) {
                let place = super::place(session).to_path_buf();
                sessions.entry(at).or_default().insert(place);
            }
        }
        let (mut open, mut closed) = (Vec::new(), Vec::new());
        for (at, space) in self.watch.spaces.iter().enumerate() {
            let input = SpaceInput {
                id: space.id(),
                name: space.label(),
                members: (space.stored.members.iter())
                    .map(|member| member.root.as_path())
                    .collect(),
                held: &space.stored.worktrees,
                sessions: sessions.remove(&at).unwrap_or_default(),
                directory: space.stored.directory.as_deref(),
            };
            if space.is_open() {
                open.push(input);
            } else {
                closed.push(input);
            }
        }
        let mut rows = space_rows(&open, &closed, all);
        // Each space's orchestrator by the record's id, never by a session's name (step 5).
        for row in &mut rows {
            let spaces = &self.watch.spaces;
            let at = spaces.find(&row.id);
            let stored = at.and_then(|at| spaces.stored(at));
            row.made_by = (stored.and_then(|s| s.made_by.as_ref())).map(|by| by.name.clone());
            row.permanent = stored.is_some_and(|s| s.permanent);
            row.wake_waits = self.wake_waits_stopped(&row.id);
            row.noted.issue = stored.map_or_else(String::new, |s| s.issue.clone());
            row.noted.slug = stored.map_or_else(String::new, |s| s.name.clone());
            row.noted.also_in = at.and_then(|at| spaces.sharing_issue(at).into_iter().next());
            let recorded = stored.and_then(|stored| stored.orchestrator.as_ref());
            row.orchestrator = recorded.and_then(|id| {
                let session = self.hosting.table().iter().find(|s| &s.id == id)?;
                Some(crate::sessions::list::Key::Hosted(session.key))
            });
        }
        // Permanent spaces first, in a part of their own; which space shows a repository's
        // worktrees was chosen in the record's order above (ADR 0275).
        rows.sort_by_key(|row| !row.permanent);
        rows
    }

    /// `root`'s worktrees: as listed, else its main checkout and `held`, the worktrees spaces
    /// hold in it. A row's pull request is its branch's open one, else the merged or closed one
    /// the spaces' record holds of it, if that is its newest (ADR 0243).
    fn worktrees_of(&self, root: &Path, held: &[PathBuf]) -> Vec<Worktree> {
        let pane = &self.watch.view.pane;
        let ended = self.watch.pulls.ended_lines();
        let ended_line = |path: &Path| ended.get(path).cloned();
        if let Some(listed) = pane.listed.get(root) {
            let pulls = pane.pulls.get(root).map_or(&[][..], Vec::as_slice);
            let mut listed = listed.clone();
            for worktree in &mut listed {
                worktree.pull = pull_line(pulls, worktree.branch.as_deref())
                    .or_else(|| ended_line(&worktree.path));
            }
            return listed;
        }
        let main = Worktree {
            path: root.to_owned(),
            primary: true,
            ..Worktree::default()
        };
        let linked = held.iter().map(|path| Worktree {
            path: path.clone(),
            pull: ended_line(path),
            ..Worktree::default()
        });
        std::iter::once(main).chain(linked).collect()
    }

    /// The worktrees open spaces hold inside each of their repositories, as oso makes them, by
    /// the repository's root: one pass over the spaces.
    fn held_worktrees(&self) -> HashMap<PathBuf, Vec<PathBuf>> {
        let mut held: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        let mut seen: HashSet<(&Path, &Path)> = HashSet::new();
        for space in self.watch.spaces.iter().filter(|space| space.is_open()) {
            for member in &space.stored.members {
                let root = member.root.as_path();
                for path in &space.stored.worktrees {
                    if path.starts_with(root) && path != root && seen.insert((root, path)) {
                        held.entry(root.to_owned()).or_default().push(path.clone());
                    }
                }
            }
        }
        held
    }

    /// The trusted projects open buffers are in, by their roots.
    fn trusted_projects(&self) -> HashMap<PathBuf, ProjectId> {
        let (mut trusted, mut seen) = (HashMap::new(), HashSet::new());
        for id in self.open_projects() {
            if seen.insert(id)
                && self.editor.project_trusted(id)
                && let Some(project) = self.editor.project(id)
            {
                trusted.entry(project.root().to_owned()).or_insert(id);
            }
        }
        trusted
    }

    /// Every linked worktree git listed, as its components spell it.
    pub(in crate::app) fn listed_worktrees(&self) -> HashSet<PathBuf> {
        let same = oso_core::project::same_place;
        let mut worktrees = HashSet::new();
        for (root, listed) in &self.watch.view.pane.listed {
            for worktree in listed.iter().filter(|w| !same(root, &w.path)) {
                worktrees.insert(worktree.path.components().collect());
            }
        }
        worktrees
    }

    /// The linked worktrees git last listed of the repository at `root`, none if it was not
    /// listed (ADR 0163).
    pub(in crate::app) fn listed_worktrees_of(&self, root: &Path) -> Vec<PathBuf> {
        let same = oso_core::project::same_place;
        let pane = &self.watch.view.pane;
        let listed = (pane.listed.iter()).find(|(listed, _)| same(listed, root));
        listed.map_or_else(Vec::new, |(_, worktrees)| {
            (worktrees.iter())
                .filter(|w| !same(root, &w.path))
                .map(|w| w.path.clone())
                .collect()
        })
    }

    /// The worktrees the open spaces hold in the repository at `root` (ADR 0163).
    pub(in crate::app) fn held_worktrees_in(&self, root: &Path) -> Vec<PathBuf> {
        let same = oso_core::project::same_place;
        let held = self.held_worktrees();
        (held.into_iter())
            .filter(|(repository, _)| same(repository, root))
            .flat_map(|(_, paths)| paths)
            .collect()
    }

    /// The repository git listed `place` as a linked worktree of, if it did.
    pub(in crate::app) fn listed_repository_of(&self, place: &Path) -> Option<PathBuf> {
        let same = oso_core::project::same_place;
        self.watch
            .view
            .pane
            .listed
            .iter()
            .find(|(root, worktrees)| {
                !same(root, place) && worktrees.iter().any(|w| same(&w.path, place))
            })
            .map(|(root, _)| root.clone())
    }

    /// Asks for `root`'s listing if it is trusted, through a buffer of it or of one of `held`,
    /// by `trusted`, and neither listed nor asked for.
    fn ask_tree_listing(
        &mut self,
        root: &Path,
        held: &[PathBuf],
        trusted: &HashMap<PathBuf, ProjectId>,
    ) {
        let pane = &self.watch.view.pane;
        if pane.listed.contains_key(root) || pane.asked.contains(root) {
            return;
        }
        let project = std::iter::once(root)
            .chain(held.iter().map(PathBuf::as_path))
            .find_map(|path| trusted.get(path).copied());
        let Some(trust) = project.and_then(|project| self.trust_for(project).ok()) else {
            return;
        };
        self.watch.view.pane.asked.insert(root.to_owned());
        let pulls = self.pulls_asked(root);
        self.worktree_jobs()
            .tree_worktrees(trust, root.to_owned(), pulls);
    }

    /// The trust a job for the repository at `root` runs under: through a buffer of it, or of
    /// one of its worktrees, in a project the editor trusts.
    pub(in crate::app) fn trusted_project(
        &self,
        root: &Path,
    ) -> Option<crate::sessions::worktree::jobs::Trust> {
        self.trusted_project_of(root)
            .and_then(|project| self.trust_for(project).ok())
    }

    /// A trusted project of a buffer in the repository at `root` or in one of the worktrees
    /// spaces hold in it.
    pub(in crate::app) fn trusted_project_of(&self, root: &Path) -> Option<ProjectId> {
        let held = self.held_worktrees();
        let held = held.get(root).map_or(&[][..], Vec::as_slice);
        let trusted = self.trusted_projects();
        std::iter::once(root)
            .chain(held.iter().map(PathBuf::as_path))
            .find_map(|path| trusted.get(path).copied())
    }

    /// Tells the worker which projects' `worktrees` directories to watch, when that changed.
    fn watch_projects(&mut self, roots: &[PathBuf]) {
        let watched: Vec<(PathBuf, PathBuf)> = roots
            .iter()
            .filter(|root| self.watch.view.pane.listed.contains_key(*root))
            .map(|root| (root.clone(), root.join(".git").join("worktrees")))
            .collect();
        if watched == self.watch.view.pane.watched {
            return;
        }
        self.watch.view.pane.watched.clone_from(&watched);
        if let Some(worker) = &self.sessions {
            worker.send(Job::Watch(watched));
        }
    }

    /// A listing for the tree came: it shows from the next drawing. A failed one leaves the
    /// worktrees spaces hold, and is said in the log only.
    pub(in crate::app) fn tree_listed(
        &mut self,
        root: PathBuf,
        result: Result<Vec<Worktree>, String>,
    ) {
        let pane = &mut self.watch.view.pane;
        pane.asked.remove(&root);
        let aside = pane.asked_aside.remove(&root);
        match result {
            Ok(worktrees) if aside => {
                pane.aside.insert(root, worktrees);
            }
            Ok(worktrees) => {
                pane.aside.remove(&root);
                pane.listed.insert(root, worktrees);
            }
            Err(why) => {
                log::info!("the tree's worktrees were not listed: {why}");
                // No read of its pull requests follows a listing that failed.
                if pane.pulls_reading.remove(&root) {
                    pane.pulls_said
                        .insert(root, (crate::sessions::spaces::stored::now_ms(), Some(why)));
                    self.lay_out_pulls_list();
                }
            }
        }
        self.watch.stale = true;
    }

    /// The worker saw these projects' worktrees change: each is listed again.
    pub(in crate::app) fn worktrees_moved(&mut self, roots: &[PathBuf]) {
        for root in roots {
            // A change the worker saw may be an agent's: it never asks `gh`.
            self.relist(root, false);
        }
        self.watch.stale = true;
    }

    /// The open pull requests of the tree's repository at `root` came (ADR 0243), each showing
    /// the review and checks it showed until theirs come; or why `gh` gave none, which keeps
    /// what the rows showed.
    pub(in crate::app) fn tree_pulls(&mut self, root: PathBuf, read: Result<TreeRead, String>) {
        let now = crate::sessions::spaces::stored::now_ms();
        let pane = &mut self.watch.view.pane;
        pane.pulls_reading.remove(&root);
        match read {
            Ok(mut read) => {
                pane.pulls_said.insert(root.clone(), (now, None));
                if read.full {
                    pane.pulls_full.insert(root.clone());
                } else {
                    pane.pulls_full.remove(&root);
                }
                if let Some(kept) = pane.pulls.get(&root) {
                    keep_checks(&mut read.open, kept);
                }
                self.record_tree_read(&root, &read);
                self.watch.view.pane.pulls.insert(root, read.open);
            }
            Err(why) => {
                log::info!("the tree's pull requests were not read: {why}");
                pane.pulls_said.insert(root, (now, Some(why)));
            }
        }
        self.lay_out_pulls_list();
        self.watch.stale = true;
    }

    /// What `root`'s read of pull requests asks for with its worktrees now, if one is due: the
    /// numbers a space's record calls open there, to follow up (ADR 0243), and its merged ones
    /// not known to have landed, to judge (ADR 0275); and whose checks to read first.
    fn pulls_asked(&mut self, root: &Path) -> Option<ReadAsked> {
        let held = self.held_front_first();
        let asked = self.pulls_due(root).then(|| ReadAsked {
            lacking: self.watch.pulls().lacking(&held),
            held,
            open: self.watch.pulls().open_numbers(root),
            merged: self.watch.pulls().to_judge(root),
        });
        if asked.is_some() {
            self.watch.view.pane.pulls_reading.insert(root.to_owned());
        }
        asked
    }

    /// Whether `root`'s open pull requests are asked for with its worktrees now: not for an
    /// agent's doing, and at most once a minute (ADR 0127, step 5b-2).
    fn pulls_due(&mut self, root: &Path) -> bool {
        if !self.pulls_ready(root) {
            return false;
        }
        self.watch
            .view
            .pane
            .pulls_read
            .insert(root.to_owned(), std::time::Instant::now());
        true
    }

    /// Whether `root`'s open pull requests may be read now, as [`Self::pulls_due`] says, without
    /// counting it as read.
    fn pulls_ready(&self, root: &Path) -> bool {
        let last = self.watch.view.pane.pulls_read.get(root);
        !self.gits.by_agent
            && last.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60))
    }

    /// What the last read of `root`'s pull requests is at, if it is on its way or gave nothing.
    pub(in crate::app) fn pulls_read_of(&self, root: &Path) -> Option<PullsRead> {
        let pane = &self.watch.view.pane;
        if pane.pulls_reading.contains(root) {
            return Some(PullsRead::Reading);
        }
        let (_, why) = pane.pulls_said.get(root)?;
        why.clone().map(PullsRead::Failed)
    }

    /// Lists again each of `roots` whose pull requests are due, with them (ADR 0322, as amended).
    pub(in crate::app) fn read_due_pulls(&mut self, roots: &[PathBuf]) {
        let mut asked = false;
        for root in roots {
            asked |= self.pulls_ready(root) && self.relist(root, true);
        }
        if asked {
            self.lay_out_pulls_list();
        }
    }

    /// The person entered the pane, as `view/entering.rs` finds: each project whose pull requests
    /// are due is listed again with them (ADR 0243).
    pub(super) fn pane_entered(&mut self) {
        let roots: Vec<PathBuf> = (self.watch.view.pane.listed.keys())
            .filter(|root| self.pulls_ready(root))
            .cloned()
            .collect();
        for root in roots {
            self.relist(&root, true);
        }
    }

    /// `g`: every project is listed again.
    pub(super) fn relist_projects(&mut self) {
        let roots: Vec<PathBuf> = self.watch.view.pane.listed.keys().cloned().collect();
        for root in roots {
            self.relist(&root, true);
        }
        self.watch.stale = true;
    }

    /// Lists `root` again, keeping its rows until the new listing comes, with its open pull
    /// requests if `pulls` and they are due: the person's `g`, never the worker's change.
    /// Whether a listing was asked for.
    fn relist(&mut self, root: &Path, pulls: bool) -> bool {
        if self.watch.view.pane.asked.contains(root) {
            return false;
        }
        let Some(trust) = self.trusted_project(root) else {
            return false;
        };
        self.watch.view.pane.asked.insert(root.to_owned());
        let pulls = if pulls { self.pulls_asked(root) } else { None };
        self.worktree_jobs()
            .tree_worktrees(trust, root.to_owned(), pulls);
        true
    }
}
