//! A worktree's rows in `*Spaces*`' tree (ADR 0131; ADR 0140, "A calm pane, as amended"): one
//! row for a worktree and its only session, called by the worktree's name, which says only its
//! pull request after it; a heading over the sessions of one with several, each called by its
//! title when its name is the worktree's (Q2); and a quiet row for one with no session.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use oso_core::syntax::Highlight;

use super::super::page::{AFTER_MARK, Edge, Heading, NO_MARK, Page, Row, Tag, under};
use super::super::{Entry, Fold, Key, Line, age_of, order};
use super::space::Rows;
use super::{SpaceRows, Tree, Worktree, dir_name};
use crate::sessions::recap::clean;
use crate::sessions::spaces::SpaceId;
use crate::sessions::state::State;

impl Page<'_> {
    /// The sessions that show of worktree `w` of `rows`, under a heading at `depth`: one row for
    /// it and its session when one shows, and else its heading, then its sessions unless it is
    /// folded: by itself, while none in it runs.
    pub(super) fn worktree(&mut self, rows: &Rows<'_, '_>, w: usize, depth: usize) {
        let (space, worktree) = (rows.space, &rows.project.worktrees[w]);
        let families = families(&rows.shown[w]);
        let dir = dir_name(&worktree.path);
        let name = name(worktree, &dir);
        if let [(only, nested)] = families.as_slice() {
            let row = (space.id.clone(), worktree.path.clone());
            (self.out.merged).push((self.out.lines.len(), row.0, row.1));
            // The only one of several in a space that asks is not called by a title, as it is one
            // row with its worktree here.
            let mut tags = pull(worktree);
            return self.family(only, nested, under(depth), |entry| {
                if entry.key == only.key {
                    (Some(name.clone()), std::mem::take(&mut tags))
                } else {
                    (label(entry, &dir).map(str::to_owned), Vec::new())
                }
            });
        }
        if families.is_empty() {
            return;
        }
        let sessions = &rows.placed[w];
        let running = sessions.iter().any(|e| e.state != State::Stopped);
        let fold = Fold::Worktree(space.id.clone(), worktree.path.clone());
        let folded = self.list.folds.folded_as(fold, !running);
        let edge = if folded {
            self.roll(sessions)
        } else {
            Edge::Nothing
        };
        self.heading(Heading {
            line: Line::Worktree(space.id.clone(), worktree.path.clone()),
            depth: depth + 1,
            folded,
            name: &name,
            tags: &self.worktree_tags(space, worktree, &name),
            edge,
            quiet: !running,
        });
        if folded {
            return;
        }
        for (top, nested) in &families {
            self.family(top, nested, under(depth + 1), |entry| {
                (label(entry, &dir).map(str::to_owned), Vec::new())
            });
        }
    }

    /// A worktree with no session: its name, quiet, its tags and its age.
    pub(super) fn bare(&mut self, space: &SpaceRows, worktree: &Worktree, depth: usize) {
        let name = name(worktree, &dir_name(&worktree.path));
        let quiet = Some(Highlight::SessionQuiet);
        let age = self.changed(worktree);
        self.row(&Row {
            line: Line::Worktree(space.id.clone(), worktree.path.clone()),
            at: under(depth),
            mark: NO_MARK,
            mark_face: None,
            gap: AFTER_MARK,
            remote: false,
            name: &name,
            name_face: quiet,
            tags: &self.worktree_tags(space, worktree, &name),
            right: age.as_slice(),
            place: 0,
            looked_up: age.as_deref().unwrap_or_default(),
            rolled: &[],
            lit: false,
        });
    }

    /// What the row of `worktree`, called `name`, says after it where no session shares it:
    /// `space X?`, its pull request, and `primary` for the main checkout where its branch is not
    /// the usual one. Its branch is left to `worktree-list` (ADR 0140, as amended on 2026-12-21).
    fn worktree_tags(
        &self,
        space: &SpaceRows,
        worktree: &Worktree,
        name: &str,
    ) -> Vec<Tag<'static>> {
        let mut tags = Vec::new();
        if let Some(other) = self.list.tree.branch_space(&space.id, worktree) {
            tags.push(Tag::telling(format!("space {}?", clean(&other.name))));
        }
        tags.extend(pull(worktree));
        let usual = matches!(name, "main" | "master");
        tags.extend((worktree.primary && !usual).then(|| Tag::new("primary")));
        tags
    }

    /// The age of a worktree with no session: since git last changed it; `now` under a minute,
    /// as a session's age (ADR 0131, Q6).
    fn changed(&self, worktree: &Worktree) -> Option<String> {
        let (wall, active) = self.list.tree.wall.zip(worktree.active)?;
        let ago = wall.duration_since(active).ok()?;
        Some(match ago.as_secs() {
            0..60 => "now".to_owned(),
            _ => age_of(ago),
        })
    }
}

/// What a row of `worktree` says of its pull request, if it has one.
fn pull(worktree: &Worktree) -> Vec<Tag<'static>> {
    (worktree.pull.as_deref())
        .map(|pull| Tag::telling(clean(pull)))
        .into_iter()
        .collect()
}

/// What `worktree` in directory `dir` is called: the main checkout by its branch, any other by
/// its directory.
fn name(worktree: &Worktree, dir: &str) -> String {
    let branch = worktree.branch.as_deref().filter(|_| worktree.primary);
    branch.map_or_else(|| dir.to_owned(), clean)
}

/// What session `entry` is called on its row under the worktree whose directory is `dir`: its
/// title when its name is the worktree's (ADR 0140, Q2), else `None`, its name. Only oso's own
/// sessions: another program's has no title it could take a name from.
pub(super) fn label<'e>(entry: &'e Entry, dir: &str) -> Option<&'e str> {
    let named_after = matches!(entry.key, Key::Hosted(_)) && entry.name == dir;
    (named_after && !entry.title.is_empty()).then_some(entry.title.as_str())
}

impl Tree {
    /// The other open space a linked worktree of space `space` may be of: the first whose slug
    /// and `/` its branch starts with, as an orchestrator names its workers' branches (ADR
    /// 0275). `M` offers it first (step 9).
    pub fn branch_space(&self, space: &SpaceId, worktree: &Worktree) -> Option<&SpaceRows> {
        let branch = worktree.branch.as_deref().filter(|_| !worktree.primary)?;
        let branch = branch.strip_prefix("refs/heads/").unwrap_or(branch);
        self.spaces.iter().find(|other| {
            other.id != *space
                && !other.noted.slug.is_empty()
                && branch.starts_with(&format!("{}/", other.noted.slug))
        })
    }

    /// The row of the worktree at `path` in open space `space`, with its project's root.
    pub fn worktree_of(&self, space: &SpaceId, path: &Path) -> Option<(&Path, &Worktree)> {
        let rows = self.spaces.iter().find(|rows| rows.id == *space)?;
        rows.projects.iter().find_map(|project| {
            let worktree = project.worktrees.iter().find(|w| w.path == path)?;
            Some((project.root.as_path(), worktree))
        })
    }
}

/// `sessions` as families: each top-level one in order, oso's own first, with the sessions
/// nested under it among them. One whose chain of parents runs in a circle stays at the top.
pub(super) fn families<'e>(sessions: &[&'e Entry]) -> Vec<(&'e Entry, Vec<&'e Entry>)> {
    let by_key: HashMap<Key, &Entry> = sessions.iter().map(|e| (e.key, *e)).collect();
    let top = |entry: &'e Entry| -> Key {
        let mut at = entry;
        let mut seen = HashSet::from([entry.key]);
        while let Some(parent) = at.parent.and_then(|key| by_key.get(&key)) {
            if !seen.insert(parent.key) {
                return entry.key;
            }
            at = parent;
        }
        at.key
    };
    let mut sorted = sessions.to_vec();
    sorted.sort_by(|a, b| {
        let external = |e: &Entry| matches!(e.key, Key::External(_));
        (external(a), order(a)).cmp(&(external(b), order(b)))
    });
    let mut families: Vec<(&Entry, Vec<&Entry>)> = Vec::new();
    for &entry in &sorted {
        if top(entry) == entry.key {
            families.push((entry, Vec::new()));
        }
    }
    for &entry in &sorted {
        let top = top(entry);
        if top != entry.key
            && let Some((_, nested)) = families.iter_mut().find(|(e, _)| e.key == top)
        {
            nested.push(entry);
        }
    }
    families
}
