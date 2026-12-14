//! The echo row's line in the status (ADR 0063): a message, keys in progress, an undo's
//! progress, a jump's line or isearch's, with what it says of an error (ADR 0301) and whether it
//! is a message a toast may show, and the cell where isearch composes (ADR 0158).
//!
//! Must not depend on: the host's window, threads or I/O; it reads the editor's state.

use std::ops::Range;

use super::Status;
use super::cut::text_cells;
use crate::editor::Editor;
use crate::frame::CellRect;

impl Editor {
    /// Fills in the echo area's line, after the warnings that go first on its row.
    pub(super) fn echo_into(&self, status: &mut Status) {
        let columns = (self.frame.echo.columns).saturating_sub(text_cells(status.echo_warnings()));
        status.echo.clear();
        status.composed = self.write_echo_line(columns, &mut status.echo);
        status.echo_error = self.echo_line_is_error(&status.echo);
        status.echo_message = self.echo_line_is_message(&status.echo);
    }

    /// What the echo area says: a message, or a jump's line or isearch's until a message
    /// takes its place for a key (ADR 0082, ADR 0116), into `out`, in `columns` cells. While
    /// text is composed in isearch, its line comes first, as it shows the composition. Returns
    /// where in it that is, as [`Status::composed`].
    fn write_echo_line(&self, columns: usize, out: &mut String) -> Option<Range<usize>> {
        if self.preedit.is_some() && self.isearch.is_some() {
            return self.write_isearch_line(columns, out);
        }
        // An undo's progress comes first while it goes on: what its command said shows once it
        // ends (ADR 0119).
        self.write_crossing_line(out);
        if out.is_empty() {
            out.push_str(self.echo_text());
        }
        if out.is_empty() {
            self.write_jump_line(out);
        }
        if !out.is_empty() {
            return None;
        }
        let composed = self.write_isearch_line(columns, out);
        self.write_replace_line(out);
        composed
    }

    /// The echo row's cell where text is composed in isearch: after the search string, or the
    /// row's last one past it. `None` while the echo line is not isearch's.
    pub(in crate::editor) fn search_cell(&self) -> Option<CellRect> {
        let mut status = Status::default();
        self.status_into(self.tiled_id(), &mut status);
        let before = status.echo.get(..status.composed.as_ref()?.start)?;
        let echo = self.frame.echo;
        let column = text_cells(status.echo_warnings()) + text_cells(before);
        (echo.rows > 0 && echo.columns > 0).then(|| CellRect {
            column: echo.column + column.min(echo.columns - 1),
            rows: 1,
            columns: 1,
            ..echo
        })
    }
}
