//! The keys of `*Spaces*` that act on a space or its worktree (ADR 0275): `F`, a space's
//! finish, `D`, a closed space's deletion, and `M`, a worktree's move to another space; and those
//! of a row that is a worktree's and its only session's at once (ADR 0140, "A calm pane, as
//! amended").
//!
//! Must not depend on: how a frame is drawn, or key presses.

use std::path::Path;

use oso_core::editor::RowAction;

use crate::app::App;
use crate::git::printable;
use crate::sessions::list::{Key, Line};
use crate::sessions::spaces::SpaceId;
use crate::sessions::worker::SessionKey;

/// What a key does on a row that is a worktree's and its only session's at once.
#[derive(Debug, PartialEq, Eq)]
enum Shared<'r> {
    /// `k`: the session stops, and the worktree stays.
    Stop(SessionKey),
    /// `A`: the session is archived, and the worktree stays.
    Archive(SessionKey),
    /// `RET` on a session oso cannot show: its worktree, as on a worktree's own row.
    Enter(&'r SpaceId, &'r Path),
    /// `M`: the worktree.
    Move,
    /// What it does on any session's row.
    AsSession,
}

/// What `action` does on the row `row` of a session that is `worktree`'s too. `k` and `A` say
/// what they acted on, as the row has the worktree's name.
fn shared_row<'r>(row: &Line, worktree: &'r Line, action: RowAction) -> Shared<'r> {
    match (row, worktree, action) {
        (_, _, RowAction::Move) => Shared::Move,
        (Line::Session(Key::Hosted(key)), _, RowAction::Stop) => Shared::Stop(*key),
        (Line::Session(Key::Hosted(key)), _, RowAction::Archive) => Shared::Archive(*key),
        (Line::Session(Key::External(_)), Line::Worktree(id, path), RowAction::Show) => {
            Shared::Enter(id, path)
        }
        _ => Shared::AsSession,
    }
}

impl App {
    /// `RET` or `A` on `row`, a space's or a closed one's. `RET` enters a space (ADR 0136, step
    /// 2, Q2) and reopens a closed one (Q3). `A` stops a space's sessions and sends it to
    /// `Archived spaces`, as a session's sends it to `Archived` (ADR 0136, "A chosen space is
    /// closed, as amended").
    pub(super) fn on_space_row(&mut self, row: &Line, action: RowAction) {
        let show = action == RowAction::Show;
        match row {
            // Its orchestrator when it has one (ADR 0136, step 3), else its first session that
            // can be shown, else the space entered (ADR 0254).
            Line::Space(id) => match self.watch.spaces.find(id) {
                Some(at) if show => self.jump_to_space(at),
                Some(at) => {
                    // A held key's repeats are not meant for where point goes next.
                    self.held_key.point_moved();
                    self.close_space(at);
                }
                None => {}
            },
            Line::ClosedSpace(id) if show => {
                let at = self.watch.spaces.find(id);
                let space = at.and_then(|at| self.watch.spaces.get(at));
                if let Some(name) = space.map(|space| space.name().to_owned()) {
                    self.space_request(oso_core::editor::SpaceRequest::Reopen(name));
                }
            }
            Line::ClosedSpace(_) => self.editor.message("RET opens it again"),
            _ => {}
        }
    }

    /// `action` on the row `row` of a session that is `worktree`'s too, where that differs from
    /// a session's own row: whether it was done.
    pub(super) fn on_shared_row(&mut self, row: &Line, worktree: &Line, action: RowAction) -> bool {
        match shared_row(row, worktree, action) {
            Shared::Stop(key) => self.stop_session(key, true),
            Shared::Archive(key) => {
                self.on_session(key, action);
                let name = self.name_on_row(key);
                self.editor.message(format!(
                    "Session {name} archived, its worktree kept: A on it in Archived brings it back"
                ));
            }
            Shared::Enter(id, path) => self.enter_worktree(id, path),
            Shared::Move => self.worktree_move_on_row(worktree),
            Shared::AsSession => return false,
        }
        true
    }

    /// Hangs up session `key`, and says so where its row is its worktree's too, `shared`.
    pub(super) fn hang_up_on_row(&mut self, key: SessionKey, shared: bool) {
        if !shared {
            return self.hang_up_session(key);
        }
        let name = self.name_on_row(key);
        let said = match self.stop_quietly(key) {
            true => format!("Session {name} stopped, its worktree kept: r on its row resumes it"),
            false => format!("Session {name} does not run; its worktree is kept"),
        };
        self.editor.message(said);
    }

    fn name_on_row(&self, key: SessionKey) -> String {
        let session = self.hosting.table().get(key);
        session.map_or_else(String::new, |session| printable(&session.name, 60))
    }

    /// `F`, `D` or `M` on a row of `*Spaces*`: the plan of the finish of the open space on it,
    /// of the deletion of the closed one, as `space-finish` and `space-delete` show them, or the
    /// move of the linked worktree on it to another space (ADR 0275).
    pub(super) fn space_plan_on_row(&mut self, row: &Line, action: RowAction) {
        let found = |id| self.watch.spaces.find(id);
        match (row, action) {
            (Line::Space(id), RowAction::Finish) => {
                if let Some(at) = found(id) {
                    self.space_finish_at(at);
                }
            }
            (Line::ClosedSpace(id), RowAction::Delete) => {
                if let Some(at) = found(id) {
                    self.space_delete_at(at);
                }
            }
            (_, RowAction::Move) => self.worktree_move_on_row(row),
            (_, RowAction::Finish) => {
                (self.editor).message("F finishes a space: on an open space's row")
            }
            _ => (self.editor).message("D deletes a space: on a closed space's row"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use oso_core::editor::{PullAct, RowAction};

    use super::{Shared, shared_row};
    use crate::sessions::list::{Key, Line};
    use crate::sessions::spaces::SpaceId;

    const PATH: &str = "/r/.claude/worktrees/api";

    fn worktree(id: &SpaceId) -> Line {
        Line::Worktree(id.clone(), PathBuf::from(PATH))
    }

    /// Each key on a worktree and its only session's one row: the session's, but `M`. Above all,
    /// `k` stops the session and never takes the worktree.
    #[test]
    fn every_key_but_m_acts_on_the_session_of_a_shared_row() {
        let id = SpaceId::from_random([1; 16]);
        let (row, worktree) = (Line::Session(Key::Hosted(7)), worktree(&id));
        let does = |action: RowAction| shared_row(&row, &worktree, action);
        assert_eq!(does(RowAction::Stop), Shared::Stop(7));
        assert_eq!(does(RowAction::Archive), Shared::Archive(7));
        assert_eq!(does(RowAction::Move), Shared::Move);
        for action in [
            RowAction::Show,
            RowAction::Fold,
            RowAction::Pin,
            RowAction::Resume,
            RowAction::Explain,
            RowAction::Rename,
            RowAction::WakesToggle,
            // Its own worktree is looked up for these two (`View::worktree_at`).
            RowAction::Pull(PullAct::Open),
            RowAction::Pull(PullAct::CopyLink),
            // Each says whose key it is, as on any session's or worktree's row.
            RowAction::Finish,
            RowAction::Delete,
        ] {
            assert_eq!(does(action), Shared::AsSession, "{action:?}");
        }
    }

    /// A session run outside oso, which no key acts on: `RET` still goes to its worktree.
    #[test]
    fn with_a_session_oso_cannot_show_ret_goes_to_the_worktree() {
        let id = SpaceId::from_random([1; 16]);
        let (row, worktree) = (Line::Session(Key::External(9)), worktree(&id));
        let does = |action: RowAction| shared_row(&row, &worktree, action);
        assert_eq!(does(RowAction::Show), Shared::Enter(&id, Path::new(PATH)));
        assert_eq!(does(RowAction::Move), Shared::Move);
        for action in [RowAction::Stop, RowAction::Archive, RowAction::Rename] {
            assert_eq!(does(action), Shared::AsSession, "{action:?}");
        }
    }
}
