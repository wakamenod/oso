//! The keys of `*Spaces*` that act on a space or its worktree (ADR 0275): `F`, a space's
//! finish, `D`, a closed space's deletion, and `M`, a worktree's move to another space.
//!
//! Must not depend on: how a frame is drawn, or key presses.

use oso_core::editor::RowAction;

use crate::app::App;
use crate::sessions::list::Line;

impl App {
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
