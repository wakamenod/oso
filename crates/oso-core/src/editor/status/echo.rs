//! The echo row's line in the status (ADR 0063): a message, keys in progress, an undo's
//! progress, a jump's line or isearch's, with what it says of an error (ADR 0301), whether a
//! toast may show it, a message's or the keys tell, the search card's line (ADR 0301, B2), and
//! the cell where isearch composes (ADR 0158).
//!
//! Must not depend on: the host's window, threads or I/O; it reads the editor's state.

use std::ops::Range;

use super::Status;
use super::cut::text_cells;
use crate::editor::messages::Said;
use crate::editor::{Editor, Replace};
use crate::frame::{CellRect, PixelGrid};

/// Which kind of line the echo row's is, for where a toast shows it (ADR 0301, B2).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Keys in progress, an undo's progress or a message said as a tell: the keys tell's,
    /// [`Status::echo_is_tell`].
    Tell,
    /// A jump's line: a message's toast's, as [`Status::echo_is_message`] says.
    Jump,
    /// query-replace's line.
    Replace,
    /// A message, isearch's line, or nothing.
    Other,
}

impl Editor {
    /// Fills in the echo area's line, after the warnings that go first on its row.
    pub(super) fn echo_into(&self, status: &mut Status) {
        let columns = (self.frame.echo.columns).saturating_sub(text_cells(status.echo_warnings()));
        status.echo.clear();
        let (composed, kind) = self.write_echo_line(columns, &mut status.echo);
        status.composed = composed;
        status.echo_error = self.echo_line_is_error(&status.echo);
        // A jump's line shows where a message's toast does, away from the line labels at the
        // window's left (ADR 0301, B2a, as the author chose).
        status.echo_message = self.echo_line_is_message(&status.echo) || kind == Kind::Jump;
        status.echo_tell = kind == Kind::Tell;
        let said = self.echo_line_said(&status.echo);
        status.echo_done = said == Some(Said::Done);
        status.echo_at_point = said == Some(Said::AtPoint);
        let asks = self.replace().is_some_and(Replace::asks);
        // The search card keeps its line whatever the echo line says (ADR 0301, B2b).
        status.search.clear();
        status.search_composed = None;
        let card = self.search_card();
        status.replace_asks = asks && (card.is_some() || kind == Kind::Replace);
        if let Some(card) = card {
            status.search_composed = self.write_isearch_card(card.columns, &mut status.search);
            self.write_replace_line(&mut status.search);
        }
    }

    /// What the echo area says: a message, or a jump's line or isearch's until a message
    /// takes its place for a key (ADR 0082, ADR 0116), into `out`, in `columns` cells. While
    /// text is composed in isearch, its line comes first, as it shows the composition. Returns
    /// where in it that is, as [`Status::composed`], and which kind of line it is.
    fn write_echo_line(&self, columns: usize, out: &mut String) -> (Option<Range<usize>>, Kind) {
        if self.preedit.is_some() && self.isearch.is_some() {
            return (self.write_isearch_line(columns, out), Kind::Other);
        }
        // An undo's progress comes first while it goes on: what its command said shows once it
        // ends (ADR 0119).
        self.write_crossing_line(out);
        if !out.is_empty() {
            return (None, Kind::Tell);
        }
        out.push_str(self.echo_text());
        if !out.is_empty() {
            let keys = !self.keys_in_progress.is_empty() || self.echo_said_as_tell();
            return (None, if keys { Kind::Tell } else { Kind::Other });
        }
        self.write_jump_line(out);
        if !out.is_empty() {
            return (None, Kind::Jump);
        }
        let composed = self.write_isearch_line(columns, out);
        if !out.is_empty() {
            return (composed, Kind::Other);
        }
        self.write_replace_line(out);
        (composed, Kind::Replace)
    }

    /// Whether the echo row has the frame's warnings for `window` in `regions`: where it has no
    /// status row of its own and is not docked.
    pub(in crate::editor) fn warnings_on_echo_row(
        window: &crate::window::Window,
        regions: &crate::frame::WindowRegions,
    ) -> bool {
        regions.header.rows == 0 && window.docked().is_none()
    }

    /// The cell where text is composed in isearch, after the search string, or the line's last
    /// one past it: in the search card while it shows (ADR 0301, B2b), and otherwise on the echo
    /// row. With it, `grid` on the grid it is drawn on, and the cells its line takes. `None`
    /// while the line is not isearch's.
    pub(in crate::editor) fn search_cell(
        &self,
        grid: PixelGrid,
    ) -> Option<(CellRect, PixelGrid, CellRect)> {
        let mut status = Status::default();
        self.status_into(self.tiled_id(), &mut status);
        let (line, grid, column) = match self.search_card() {
            Some(card) => {
                let before = status
                    .search
                    .get(..status.search_composed.as_ref()?.start)?;
                (card, self.search_card_grid(grid), text_cells(before))
            }
            None => {
                let before = status.echo.get(..status.composed.as_ref()?.start)?;
                let echo = self.frame.echo;
                let column = text_cells(status.echo_warnings()) + text_cells(before);
                (echo, self.frame.grid_of(grid, echo), column)
            }
        };
        let cell = CellRect {
            column: line.column + column.min(line.columns.checked_sub(1)?),
            rows: 1,
            columns: 1,
            ..line
        };
        (line.rows > 0).then_some((cell, grid, line))
    }
}
