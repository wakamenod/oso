//! What `*Spaces*`' tree shows under its spaces (ADR 0131, ADR 0136): `Other projects`,
//! `Archived` and `Archived spaces`, each one quiet row with its count while it is folded.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.

use std::path::Path;

use oso_core::syntax::Highlight;

use super::super::page::{AFTER_MARK, Edge, Heading, Page, Row, Tag, placed, under};
use super::super::{Entry, Fold, Group, Line, group_name, mark, order};
use super::{ClosedSpace, dir_name};
use crate::sessions::recap::clean;
use crate::sessions::state::State;

impl Page<'_> {
    /// `Other projects`, the sessions of `other` by their directories; then the `archived`
    /// ones; then the closed spaces.
    pub(super) fn rest(&mut self, other: &mut [(&Path, Vec<&Entry>)], archived: &[&Entry]) {
        self.in_space = false;
        self.part();
        let total = other.iter().map(|(_, sessions)| sessions.len()).sum();
        if self.group(Group::Other, total) {
            other.sort_by_cached_key(|(dir, _)| dir_name(dir));
            for (dir, sessions) in other {
                let dir = dir_name(dir);
                sessions.sort_by(|a, b| order(a).cmp(&order(b)));
                for entry in sessions {
                    let tag = (entry.name != dir).then(|| Tag::new(dir.clone()));
                    self.session(entry, under(0), None, tag.into_iter().collect());
                }
            }
        }
        if self.group(Group::Archived, archived.len()) {
            let mut archived = archived.to_vec();
            archived.sort_by(|a, b| order(a).cmp(&order(b)));
            for entry in archived {
                self.session(entry, under(0), None, placed(entry));
            }
        }
        let closed = &self.list.tree.closed;
        if self.group(Group::ArchivedSpaces, closed.len()) {
            for space in closed {
                self.closed(space);
            }
        }
    }

    /// The heading of `group` of `count` rows, if it has any, and whether it is open.
    fn group(&mut self, group: Group, count: usize) -> bool {
        if count == 0 {
            return false;
        }
        let folded = self.list.folds.folded(&Fold::Group(group.clone()));
        self.heading(Heading {
            line: Line::Header(group.clone()),
            depth: 0,
            folded,
            name: group_name(&group),
            tags: &[],
            edge: Edge::Says(count.to_string()),
            quiet: folded,
        });
        !folded
    }

    /// A closed space: its name, how many worktrees it kept, and its title (ADR 0275). `RET`
    /// on it opens it again.
    fn closed(&mut self, space: &ClosedSpace) {
        let mut tags = Vec::new();
        match space.kept {
            0 => {}
            1 => tags.push(Tag::new("1 worktree kept")),
            n => tags.push(Tag::new(format!("{n} worktrees kept"))),
        }
        if !space.title.is_empty() {
            tags.push(Tag::new(clean(&space.title)));
        }
        let quiet = Some(Highlight::SessionQuiet);
        self.row(&Row {
            line: Line::ClosedSpace(space.id.clone()),
            at: under(0),
            mark: mark(State::Stopped),
            mark_face: quiet,
            gap: AFTER_MARK,
            remote: false,
            name: &clean(&space.name),
            name_face: quiet,
            tags: &tags,
            right: &[],
            place: 0,
            right_face: quiet,
            rolls: false,
            lit: false,
        });
    }
}
