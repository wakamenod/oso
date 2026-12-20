//! The list of pull requests laid out from what the app keeps (ADR 0243): the spaces, their
//! record, what the tree last read of their repositories, and an add that failed.
//!
//! Must not depend on: the jobs, key presses or how a frame is drawn. The words are the text's
//! own module's.

use std::path::{Path, PathBuf};

use oso_core::editor::Editor;

use super::PullsList;
use crate::app::sessions::watch::Watch;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::SpacePull;
use crate::sessions::spaces::pulls::view::{Laid, NotAdded, Section, Seen, lay_out};

impl Watch {
    /// `list`'s text, from the record and what the tree last read, as of `now`, in ms
    /// since 1970, at the local `offset` from UTC.
    pub(super) fn laid_list(&self, list: &PullsList, (now, offset): (u64, i32)) -> Laid {
        let wanted = list.space.clone();
        let spaces: Vec<(SpaceId, String)> = (self.spaces.iter())
            .filter(|space| match &wanted {
                Some(id) => space.id() == id,
                None => space.is_open(),
            })
            .map(|space| (space.id().clone(), space.label().to_owned()))
            .collect();
        let pane = &self.view.pane;
        let sections: Vec<Section<'_>> = (spaces.iter())
            .map(|(id, name)| {
                let pulls: Vec<&SpacePull> = self.pulls.of_space(id).collect();
                let repositories = self.space_repositories(id, &pulls);
                let said = || {
                    (repositories.iter())
                        .filter_map(|(_, root)| pane.pulls_said.get_key_value(root))
                };
                let unread = said()
                    .filter_map(|(root, (_, why))| Some((root.as_path(), why.as_deref()?)))
                    .collect();
                let given = || said().filter(|(_, (_, why))| why.is_none());
                let open = |(root, _): (&PathBuf, _)| pane.pulls.get(root).map_or(0, Vec::len);
                Section {
                    name,
                    pulls,
                    read: given().map(|(_, (read, _))| *read).max(),
                    unread,
                    reading: (repositories.iter())
                        .any(|(_, root)| pane.pulls_reading.contains(root)),
                    whole: given().count() == repositories.len(),
                    open: given().map(open).sum(),
                    full: given().any(|(root, _)| pane.pulls_full.contains(root)),
                    adds: wanted.is_some(),
                    not_added: list.not_added.as_ref(),
                    repositories,
                }
            })
            .collect();
        let checks = |pull: &SpacePull| {
            let open = pane.pulls.get(&pull.root)?;
            let found = open.iter().find(|open| open.number == pull.number)?;
            Some(found.checks())
        };
        let gone = |pull: &SpacePull| {
            let space = (self.spaces.find(&pull.space)).and_then(|at| self.spaces.get(at));
            !space.is_some_and(|space| space.stored.holds_worktree(&pull.worktree))
        };
        let seen = Seen {
            now,
            offset,
            checks: &checks,
            gone: &gone,
            columns: list.columns,
        };
        lay_out(&sections, &seen)
    }

    /// The repositories of space `id`, by their names in it and their roots: its members', and
    /// those its pull requests were found in, by their names on GitHub.
    pub(super) fn space_repositories(
        &self,
        id: &SpaceId,
        pulls: &[&SpacePull],
    ) -> Vec<(String, PathBuf)> {
        let spaces = &self.spaces;
        let mut named = (spaces.find(id)).map_or_else(Vec::new, |at| spaces.member_names(at));
        for pull in pulls {
            if !named.iter().any(|(_, root)| *root == pull.root) {
                let name = pull.repo.rsplit('/').next().unwrap_or_default().to_owned();
                named.push((name, pull.root.clone()));
            }
        }
        named
    }

    /// Notes at `now` that `gh` may not run in the repository at `root`, which the list says.
    pub(super) fn pulls_untrusted(&mut self, root: &Path, now: u64) {
        let why = "oso does not trust it".to_owned();
        (self.view.pane.pulls_said).insert(root.to_owned(), (now, Some(why)));
    }

    /// Says why `typed` was not added to `space`: in the space's list, where it stands until the
    /// next `+`, `g` or opening, in place of what the echo area says is under way, `reading`; or
    /// in the echo area once that list is closed.
    pub(super) fn say_not_added(
        &mut self,
        editor: &mut Editor,
        (space, typed, why): (&SpaceId, &str, Vec<String>),
        reading: &[String],
    ) {
        let not_added = NotAdded {
            typed: typed.trim().to_owned(),
            why,
        };
        let list = (self.pulls_list.as_mut())
            .filter(|list| list.space.as_ref() == Some(space) && list.is_open(editor));
        match list {
            Some(list) => {
                list.not_added = Some(not_added);
                for said in reading {
                    editor.clear_echo_saying(said);
                }
            }
            None => editor.message(not_added.said()),
        }
    }
}

#[cfg(test)]
mod tests;
