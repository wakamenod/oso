//! `No space` in `*Spaces*`' tree (ADR 0140, "Sessions in no space, as amended"): the sessions
//! that are in no space, under a row for each folder they run in, below the spaces. It opens and
//! folds as a space does: open while it is in front or shows the session of the tree's window,
//! else those that wait for the person or failed, by name. A folder's row never moves when a
//! state changes: folders go by name, and those of one name say what is above them.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use super::super::page::{Edge, Heading, Page, asks, busy, under};
use super::super::{Entry, Extent, Fold, Line, Part};
use super::dir_name;
use super::worktree::{families, label};
use crate::sessions::recap::clean;

/// What the part, and a list that names a session's space, calls it.
pub const NO_SPACE: &str = "no space";

impl Page<'_> {
    /// The part of `sessions`, all in no space; nothing with none.
    pub(super) fn no_space(&mut self, sessions: &[&Entry]) {
        if sessions.is_empty() {
            return;
        }
        let list = self.list;
        let front = list.tree.no_space_front || list.tree.front_space.is_none();
        let auto = if front || list.folds.reveals(&Part::NoSpace) {
            Extent::Whole
        } else if sessions.iter().any(|e| asks(e)) {
            Extent::Asking
        } else {
            Extent::Folded
        };
        let extent = list.folds.space(&Part::NoSpace, auto);
        let shows = |e: &&Entry| extent == Extent::Whole || list.folds.shows(e.key, asks(e));
        let hidden: Vec<&Entry> = match extent {
            Extent::Folded => sessions.to_vec(),
            _ => sessions.iter().copied().filter(|e| !shows(e)).collect(),
        };
        let edge =
            if extent == Extent::Asking && !hidden.is_empty() && !hidden.iter().any(|e| busy(e)) {
                Edge::Says(format!("{} more", hidden.len()))
            } else {
                self.roll(&hidden)
            };
        let folded = extent == Extent::Folded;
        self.heading(Heading {
            line: Line::NoSpace,
            depth: 0,
            folded,
            name: "No space",
            tags: &[],
            quiet: folded && !matches!(edge, Edge::Rolls(..)),
            edge,
        });
        if folded {
            return;
        }
        for (name, path, theirs) in folders(sessions) {
            let shown: Vec<&Entry> = theirs.iter().copied().filter(|e| shows(e)).collect();
            if !shown.is_empty() {
                self.folder(&name, path, &theirs, &shown);
            }
        }
    }

    /// The row of the folder at `path`, called `name`, then `shown` of its `sessions` unless it
    /// is folded.
    fn folder(&mut self, name: &str, path: &Path, sessions: &[&Entry], shown: &[&Entry]) {
        let folded = self.list.folds.folded(&Fold::Folder(path.to_owned()));
        let edge = if folded {
            self.roll(sessions)
        } else {
            Edge::Nothing
        };
        self.heading(Heading {
            line: Line::Folder(path.to_owned()),
            depth: 1,
            folded,
            name,
            tags: &[],
            quiet: folded && !matches!(edge, Edge::Rolls(..)),
            edge,
        });
        if folded {
            return;
        }
        let dir = dir_name(path);
        for (top, nested) in &families(shown) {
            self.family(top, nested, under(1), |entry| {
                (label(entry, &dir).map(str::to_owned), Vec::new())
            });
        }
    }
}

/// The folders `sessions` run in, by what their rows say, each with its sessions.
fn folders<'e>(sessions: &[&'e Entry]) -> Vec<(String, &'e Path, Vec<&'e Entry>)> {
    let mut at: HashMap<&Path, usize> = HashMap::new();
    let mut folders: Vec<(&Path, Vec<&Entry>)> = Vec::new();
    for &entry in sessions {
        let path = entry.dir.as_deref().unwrap_or(Path::new(""));
        let at = *at.entry(path).or_insert_with(|| {
            folders.push((path, Vec::new()));
            folders.len() - 1
        });
        folders[at].1.push(entry);
    }
    let paths: Vec<&Path> = folders.iter().map(|(path, _)| *path).collect();
    let mut named: Vec<_> = (called(&paths).into_iter().zip(folders))
        .map(|(name, (path, sessions))| (name, path, sessions))
        .collect();
    named.sort_by(|a, b| (a.0.to_lowercase(), a.1).cmp(&(b.0.to_lowercase(), b.1)));
    named
}

/// What each of `paths`, all different, is called: its last name, after as many of those above it
/// as tell it from the others of that name.
fn called(paths: &[&Path]) -> Vec<String> {
    let end = |path: &Path, count: usize| -> String {
        let names: Vec<Component<'_>> = (path.components())
            .filter(|part| !matches!(part, Component::RootDir | Component::Prefix(_)))
            .collect();
        if names.is_empty() {
            return dir_name(path);
        }
        let last: PathBuf = names[names.len().saturating_sub(count)..].iter().collect();
        clean(&last.to_string_lossy())
    };
    let deepest = (paths.iter().map(|path| path.components().count()))
        .max()
        .unwrap_or(1);
    let mut names: Vec<String> = paths.iter().map(|path| end(path, 1)).collect();
    for count in 2..=deepest {
        let mut of: HashMap<&str, usize> = HashMap::new();
        for name in &names {
            *of.entry(name).or_default() += 1;
        }
        let alike: Vec<usize> = (0..names.len())
            .filter(|&at| of[names[at].as_str()] > 1)
            .collect();
        if alike.is_empty() {
            break;
        }
        for at in alike {
            names[at] = end(paths[at], count);
        }
    }
    names
}

#[cfg(test)]
#[path = "no_space_tests.rs"]
mod tests;
