//! `o` and `y` on a row of `*Spaces*` (ADR 0243): the pull request a worktree's row stands for,
//! or the one of the worktree a session's row hangs from; on an orchestrator's row, the
//! space's. With several, the open one, else the newest (Q3). The record alone answers: the
//! worktree's newest read went into it, and nothing here asks `gh`.
//!
//! Must not depend on: key presses or how a frame is drawn.

use std::path::{Path, PathBuf};

use oso_core::editor::PullAct;
use oso_core::project::same_place;

use crate::app::App;
use crate::git::printable;
use crate::sessions::list::{Key, Line};
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::first_of;
use crate::sessions::spaces::pulls::view::target;

/// What a row's pull request is looked for in.
enum Of {
    /// A worktree of a space, by its directory.
    Worktree(SpaceId, PathBuf),
    /// A whole space, from its orchestrator's row.
    Space(SpaceId),
}

impl App {
    /// `o` or `y` on line `line` of `*Spaces*`.
    pub(in crate::app) fn row_pull(&mut self, line: usize, act: PullAct) {
        // A space's row: its issue's (ADR 0275, section 8).
        if let Some(Line::Space(id) | Line::ClosedSpace(id)) = self.sessions_line(line) {
            let id = id.clone();
            return self.row_issue(&id, act);
        }
        let Some(of) = self.row_pulls_of(line) else {
            return self.editor.message(
                "o and y act on a worktree's row, a session's under one, or an orchestrator's",
            );
        };
        let pulls = &self.watch.pulls;
        let found = match &of {
            Of::Worktree(id, path) => {
                first_of((pulls.of_space(id)).filter(|pull| same_place(&pull.worktree, path)))
            }
            Of::Space(id) => first_of(pulls.of_space(id)),
        };
        match found.map(target) {
            Some(target) => self.act_on_pull(&target, act),
            None => {
                let name = match &of {
                    Of::Worktree(_, path) => self.listed_branch(path),
                    Of::Space(id) => (self.watch.spaces.find(id))
                        .map_or_else(|| id.as_str().to_owned(), |at| self.space_label(at)),
                };
                self.editor.message(format!(
                    "No pull request known for {}: g reads them",
                    printable(&name, 80)
                ));
            }
        }
    }

    /// What line `line`'s pull request is looked for in: a worktree's row's worktree; an
    /// orchestrator's row's space; another session's row's worktree, the one it hangs from.
    fn row_pulls_of(&self, line: usize) -> Option<Of> {
        match self.sessions_line(line)? {
            Line::Worktree(id, path) => Some(Of::Worktree(id.clone(), path.clone())),
            Line::Session(key) => {
                if let Some(id) = self.space_of_orchestrator(*key) {
                    return Some(Of::Space(id));
                }
                let (id, path) = hung_from(&self.watch.view.lines, line)?;
                Some(Of::Worktree(id.clone(), path.clone()))
            }
            _ => None,
        }
    }

    /// The space whose orchestrator, as its record names it, session `key` is.
    fn space_of_orchestrator(&self, key: Key) -> Option<SpaceId> {
        let Key::Hosted(key) = key else {
            return None;
        };
        let session = self.hosting.table().get(key)?;
        let spaces = &self.watch.spaces;
        let at = spaces.orchestrated_by(&session.id)?;
        Some(spaces.get(at)?.id().clone())
    }

    /// The branch of the worktree at `path`, as git last listed it, else its directory's name.
    fn listed_branch(&self, path: &Path) -> String {
        let listed = (self.watch.view.pane.listed.values())
            .flatten()
            .find(|worktree| same_place(&worktree.path, path));
        listed
            .and_then(|worktree| worktree.branch.as_deref())
            .map(|branch| branch.strip_prefix("refs/heads/").unwrap_or(branch))
            .filter(|branch| !branch.is_empty())
            .map_or_else(
                || {
                    path.file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
                },
                str::to_owned,
            )
    }
}

/// The worktree the session's row at `line` of `lines` hangs from: the row above its run of
/// sessions, if that is a worktree's. A session listed by state, under a group's heading, hangs
/// from none.
fn hung_from(lines: &[Line], line: usize) -> Option<(&SpaceId, &PathBuf)> {
    let above = lines.get(..line)?;
    let row = above
        .iter()
        .rev()
        .find(|row| !matches!(row, Line::Session(_)))?;
    match row {
        Line::Worktree(id, path) => Some((id, path)),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
