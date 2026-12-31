//! The tree of `*Spaces*` (ADR 0131, step 2; ADR 0136, step 2): each open issue space, its
//! repositories, the worktrees it shows of each, the main checkout first and then the newest
//! made, and the sessions in each, the most urgent first. A worktree of one session is one row
//! (ADR 0140, "A calm pane, as amended"). An external session in a worktree of the tree is
//! listed under it, quiet; every other one goes in `Other projects`. The worktrees with no
//! session and no pull request go in a folded row of their repository's; closed spaces go in
//! `Archived spaces`, their sessions with the archived ones. The sessions in no space have a part of
//! their own below the spaces (`no_space`). A space's row never moves when a
//! state changes, nor does a worktree's: urgency shows in the marks, and in the roll-ups of what
//! is folded. Permanent spaces come first, each saying so (ADR 0275).
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

mod choose;
mod no_space;
mod order;
mod rest;
mod shown;
mod space;
mod worktree;

pub use choose::{SpaceInput, space_rows};
pub use no_space::NO_SPACE;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use super::{Entry, List, Page, Rendered, unmarked};
use crate::sessions::recap::clean;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::home::Home;

/// A project of the tree: a repository with a space in this oso.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Project {
    pub root: PathBuf,
    pub name: String,
    pub worktrees: Vec<Worktree>,
}

/// A worktree of a project: as git lists it in a trusted project, else a directory where a
/// session of the project runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// Its branch, from git, untrusted text.
    pub branch: Option<String>,
    /// The commit checked out, when git named one.
    pub commit: Option<String>,
    /// The main checkout.
    pub primary: bool,
    /// When it was made: the newest come first after the main checkout.
    pub made: Option<SystemTime>,
    /// When git last changed in it, for the age of one with no session.
    pub active: Option<SystemTime>,
    /// Its branch's open pull request, as its row shows it (ADR 0127, step 5b-2), else the
    /// merged or closed one a space's record holds of it (ADR 0243).
    pub pull: Option<String>,
}

/// An open space of the tree (ADR 0136): its repositories, each with the worktrees the space
/// shows of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpaceRows {
    pub id: SpaceId,
    pub name: String,
    pub projects: Vec<Project>,
    /// Its own directory, where its orchestrator runs (ADR 0136, step 3).
    pub directory: Option<PathBuf>,
    /// Its orchestrator's session, which the record names: the others in its directory are
    /// earlier ones (step 5).
    pub orchestrator: Option<super::Key>,
    /// The session whose `space_new` made it, if an agent's did, which its row names
    /// (ADR 0265).
    pub made_by: Option<String>,
    /// Whether the person marked it permanent: the tree lists such spaces first (ADR 0275).
    pub permanent: bool,
    /// Its slug and issue, and the other space sharing it, for its rows (ADR 0275).
    pub noted: space::Noted,
    /// Whether workers' ends wait for its orchestrator, which does not run (ADR 0302).
    pub wake_waits: bool,
}

/// A closed space, listed in `Archived spaces`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedSpace {
    pub id: SpaceId,
    pub name: String,
    pub title: String,
    /// How many worktrees its record still holds: those its finish, or its close, kept
    /// (ADR 0275).
    pub kept: usize,
}

/// What the tree shows besides the sessions.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub spaces: Vec<SpaceRows>,
    pub closed: Vec<ClosedSpace>,
    /// The space in front.
    pub front_space: Option<SpaceId>,
    /// The sessions in no space are in front, with the windows of spaces off (ADR 0194).
    pub no_space_front: bool,
    /// The wall-clock time the render's `now` stands for, for worktrees' activity.
    pub wall: Option<SystemTime>,
    /// The home directory: a repository that holds it shows only its own space's sessions below
    /// its root.
    pub home: Home,
}

/// A worktree of the tree, by space, repository and worktree, with its path's bytes, and whether
/// it holds the home directory.
type At<'t> = (usize, usize, usize, &'t [u8], bool);

/// Where a session goes in the tree.
enum Place<'e> {
    /// Under worktree `.2` of repository `.1` of space `.0`.
    Worktree(usize, usize, usize),
    /// Space `.0`'s orchestrator, in the space's own directory.
    Orchestrator(usize),
    /// With the sessions in no space.
    NoSpace,
    /// In `Other projects`, under this directory.
    Other(&'e Path),
    Archived,
}

/// A space's sessions, by repository and worktree, as placed.
type Placed<'e> = Vec<Vec<Vec<&'e Entry>>>;

/// What the tree calls a session, as the session switches list it (ADR 0136, as amended).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeName<'e> {
    /// Its title where its name is its worktree's (ADR 0140, Q2), else its name; without the
    /// marks a row may not begin with.
    pub label: &'e str,
    /// What it is in its space's own directory: `orchestrator`, or `earlier` for one it
    /// replaced (ADR 0136, step 3).
    pub tag: Option<&'static str>,
    /// Its repository's name, where its space has two or more and it runs in one of them
    /// (ADR 0332).
    pub repository: Option<&'e str>,
}

impl List {
    /// The projects and worktrees the tree shows, and the space in front (ADR 0131). What the
    /// person folded or opened stays so when the space in front changes (ADR 0140, "A calm pane,
    /// as amended").
    pub fn set_tree(&mut self, tree: Tree) {
        let front = |tree: &Tree| (tree.front_space.clone(), tree.no_space_front);
        if front(&tree) != front(&self.tree) {
            self.folds.look_again();
        }
        self.tree = tree;
    }

    /// What each of `entries` is called where its worktree is not beside it, in order, whatever
    /// the list is grouped by.
    pub fn tree_names<'e>(&'e self, entries: &'e [Entry]) -> Vec<TreeName<'e>> {
        let spaces = &self.tree.spaces;
        let worktrees = by_depth(&self.tree);
        let named = |entry: &'e Entry, label: Option<&'e str>, tag, repository| TreeName {
            label: Some(unmarked(label.unwrap_or(&entry.name)))
                .filter(|label| !label.is_empty())
                .unwrap_or(&entry.name),
            tag,
            repository,
        };
        entries
            .iter()
            .map(|entry| match place(&worktrees, &self.tree, entry) {
                Place::Worktree(s, p, w) => {
                    let projects = &spaces[s].projects;
                    let path = &projects[p].worktrees[w].path;
                    let repository = (projects.len() > 1).then_some(projects[p].name.as_str());
                    named(
                        entry,
                        worktree::label(entry, &dir_name(path)),
                        None,
                        repository,
                    )
                }
                Place::Orchestrator(s) => {
                    let current = spaces[s].orchestrator == Some(entry.key);
                    named(
                        entry,
                        None,
                        Some(if current { "orchestrator" } else { "earlier" }),
                        None,
                    )
                }
                Place::NoSpace => {
                    let dir = entry.dir.as_deref().map(dir_name).unwrap_or_default();
                    named(entry, worktree::label(entry, &dir), None, None)
                }
                Place::Other(_) | Place::Archived => named(entry, None, None, None),
            })
            .collect()
    }

    /// The tree of `entries` for a window `width` cells wide, ages as of `now`.
    pub(super) fn render_tree(&self, entries: &[Entry], width: usize, now: Instant) -> Rendered {
        let spaces = &self.tree.spaces;
        let mut orchestrators: Vec<Vec<&Entry>> = vec![Vec::new(); spaces.len()];
        let mut placed: Vec<Placed<'_>> = spaces
            .iter()
            .map(|space| {
                (space.projects.iter())
                    .map(|project| vec![Vec::new(); project.worktrees.len()])
                    .collect()
            })
            .collect();
        let mut other: Vec<(&Path, Vec<&Entry>)> = Vec::new();
        // Each directory's place in `other`, by its bytes: cheaper than comparing paths.
        let mut other_at: HashMap<&[u8], usize> = HashMap::new();
        let mut archived = Vec::new();
        let mut no_space = Vec::new();
        let worktrees = by_depth(&self.tree);
        for entry in entries {
            match place(&worktrees, &self.tree, entry) {
                Place::Worktree(s, p, w) => placed[s][p][w].push(entry),
                Place::Orchestrator(s) => orchestrators[s].push(entry),
                Place::Other(dir) => {
                    let at = *other_at
                        .entry(dir.as_os_str().as_encoded_bytes())
                        .or_insert_with(|| {
                            other.push((dir, Vec::new()));
                            other.len() - 1
                        });
                    other[at].1.push(entry);
                }
                Place::NoSpace => no_space.push(entry),
                Place::Archived => archived.push(entry),
            }
        }
        let mut page = Page::new(self, width, now);
        page.in_space = true;
        for ((space, placed), orchestrators) in spaces.iter().zip(&placed).zip(&orchestrators) {
            page.space(space, orchestrators, placed);
        }
        page.no_space(&no_space);
        page.rest(&mut other, &archived);
        page.out
    }
}

/// Where `entry` goes: with the archived sessions when it or its space is; under the deepest
/// worktree of the tree that holds its directory, of its own space where two spaces show one;
/// else in `Other projects` by its repository, else by its directory. One that holds the home
/// directory holds only what is at it, and its own space's sessions. `worktrees` are the tree's,
/// the deepest first.
fn place<'e>(worktrees: &[At<'_>], tree: &Tree, entry: &'e Entry) -> Place<'e> {
    let closed = |id: &SpaceId| tree.closed.iter().any(|space| space.id == *id);
    // A closed space's sessions wait with the archived ones (ADR 0136, step 2).
    if entry.archived || entry.space_id.as_ref().is_some_and(closed) {
        return Place::Archived;
    }
    if entry.no_space {
        return Place::NoSpace;
    }
    let Some(dir) = entry.dir.as_deref() else {
        return Place::Other(entry.repo.as_deref().unwrap_or(Path::new("")));
    };
    // A session of a space in the space's own directory: its orchestrator.
    let own_directory = tree.spaces.iter().position(|space| {
        let here = (space.directory.as_deref()).is_some_and(|own| dir.starts_with(own));
        entry.space_id.as_ref() == Some(&space.id) && here
    });
    if let Some(s) = own_directory {
        return Place::Orchestrator(s);
    }
    let bytes = dir.as_os_str().as_encoded_bytes();
    // A main checkout two spaces show: the session's own space's.
    let own = |s: usize| entry.space_id.as_ref() == Some(&tree.spaces[s].id);
    let mut holding = (worktrees.iter())
        .filter(|(s, .., path, home)| holds(path, bytes) && (!home || *path == bytes || own(*s)));
    let Some(&(s, p, w, deepest, _)) = holding.next() else {
        return Place::Other(entry.repo.as_deref().unwrap_or(dir));
    };
    if own(s) {
        return Place::Worktree(s, p, w);
    }
    let found = holding
        .take_while(|(.., path, _)| path.len() == deepest.len())
        .find(|(other, ..)| own(*other));
    match found {
        Some(&(s, p, w, ..)) => Place::Worktree(s, p, w),
        None => Place::Worktree(s, p, w),
    }
}

/// Whether the path whose bytes are `path` holds the one whose bytes are `dir`: a byte prefix
/// that ends at a separator, as `Path::starts_with` has it, but cheaper.
fn holds(path: &[u8], dir: &[u8]) -> bool {
    dir.starts_with(path)
        && (dir.len() == path.len()
            || path.ends_with(b"/")
            || std::path::is_separator(char::from(dir[path.len()])))
}

impl Tree {
    /// The repository `root` as the first space that has it shows it.
    #[cfg(test)]
    pub fn project(&self, root: &Path) -> Option<&Project> {
        self.projects().find(|project| project.root == root)
    }

    /// The deepest worktree that holds `dir`, with its repository, as a session there is
    /// placed.
    pub fn holding(&self, dir: &Path) -> Option<(&Project, &Worktree)> {
        let bytes = dir.as_os_str().as_encoded_bytes();
        by_depth(self)
            .into_iter()
            .find(|(.., path, home)| holds(path, bytes) && (!home || *path == bytes))
            .map(|(s, p, w, ..)| {
                let project = &self.spaces[s].projects[p];
                (project, &project.worktrees[w])
            })
    }

    /// The worktree at `path` as space `id` shows it, with its repository.
    pub fn holding_in(&self, id: &SpaceId, path: &Path) -> Option<(&Project, &Worktree)> {
        let space = self.spaces.iter().find(|space| space.id == *id)?;
        space.projects.iter().find_map(|project| {
            let worktree = project.worktrees.iter().find(|w| w.path == path)?;
            Some((project, worktree))
        })
    }

    /// Every repository of every space, in their order.
    #[cfg(test)]
    pub fn projects(&self) -> impl Iterator<Item = &Project> {
        self.spaces.iter().flat_map(|space| space.projects.iter())
    }

    /// A tree of one space for each of `projects`, named and keyed after it, as a test of rows
    /// below the spaces needs.
    #[cfg(test)]
    pub fn of_projects(projects: Vec<Project>) -> Self {
        let spaces = (projects.into_iter().enumerate())
            .map(|(n, project)| SpaceRows {
                id: SpaceId::from_random([u8::try_from(n).unwrap_or(u8::MAX); 16]),
                name: project.name.clone(),
                projects: vec![project],
                directory: None,
                orchestrator: None,
                made_by: None,
                permanent: false,
                noted: space::Noted::default(),
                wake_waits: false,
            })
            .collect();
        Self {
            spaces,
            ..Self::default()
        }
    }
}

/// Every worktree of `tree`, the deepest first, so that the first that holds a directory is the
/// deepest.
fn by_depth(tree: &Tree) -> Vec<At<'_>> {
    let mut all: Vec<At<'_>> = Vec::new();
    for (s, space) in tree.spaces.iter().enumerate() {
        for (p, project) in space.projects.iter().enumerate() {
            for (w, worktree) in project.worktrees.iter().enumerate() {
                let path = worktree.path.as_os_str().as_encoded_bytes();
                let home = worktree.primary && tree.home.is_held_by(&worktree.path);
                all.push((s, p, w, path, home));
            }
        }
    }
    all.sort_by_key(|(.., path, _)| std::cmp::Reverse(path.len()));
    all
}

/// A directory's last name, as the tree shows it: cleaned as a recap is, as a path from git
/// or Claude Code's registry may hold any character.
fn dir_name(path: &Path) -> String {
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    clean(&name)
}

#[cfg(test)]
mod home_tests;
#[cfg(test)]
mod marks_tests;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
pub(super) mod tests;
