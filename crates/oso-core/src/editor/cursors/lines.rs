//! A cursor on each line of the region (ADR 0091), as `C-S-c C-S-c` puts them.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.

use std::ops::RangeInclusive;

use super::CursorError;
use crate::display_map::DisplayPoint;
use crate::editor::Editor;
use crate::motion;
use crate::selection::{Goal, MAX_CURSORS, Selection, SelectionSet};
use crate::sum_tree::Bias;

impl Editor {
    /// Does what [`Editor::edit_lines`] says.
    pub(super) fn cursors_on_lines(&mut self) -> Result<(), CursorError> {
        let widths = self.cell_widths();
        let (window, buffer) = self.current();
        let primary = *window.selections.primary();
        let mark = primary.mark.ok_or(CursorError::NoMark)?;
        let display = buffer.display();
        let at = display.offset_to_display_point(primary.cursor);
        let rows = lines_between(display.offset_to_display_point(mark).row, at.row);
        let text = buffer.text();
        let place =
            |row: usize| display.display_point_to_offset(DisplayPoint::new(row, 0), Bias::Left);
        let fields = (buffer.fields()).filter(|fields| {
            rows.clone()
                .any(|row| fields.nearest(text, place(row)).is_some())
        });
        let rows: Vec<usize> = rows
            .filter(|row| fields.is_none_or(|fields| fields.nearest(text, place(*row)).is_some()))
            .take(MAX_CURSORS + 1)
            .collect();
        if rows.len() > MAX_CURSORS {
            return Err(CursorError::TooMany);
        }
        let goal = primary.goal.unwrap_or(match display.line_scaled(at.row) {
            true => Goal::Scaled(at.column),
            false => Goal::Column(at.column),
        });
        let parts: Vec<Selection> = (rows.iter().copied())
            .map(|row| {
                let cursor = match goal {
                    Goal::LineEnd => motion::line_end(&display, row),
                    goal => {
                        let column = motion::goal_column(goal, display.line_scaled(row), widths);
                        display.display_point_to_offset(DisplayPoint::new(row, column), Bias::Left)
                    }
                };
                let in_field = fields.and_then(|fields| fields.nearest(text, cursor));
                Selection {
                    cursor: in_field.unwrap_or(cursor),
                    mark: None,
                    goal: Some(goal),
                }
            })
            .collect();
        let ring = *window.selections.mark_ring();
        // The mark's line and the cursor's are the ends, so the nearest to the cursor's is one.
        let primary = match rows.first() {
            Some(first) if *first >= at.row => 0,
            _ => rows.len().saturating_sub(1),
        };
        let Some(set) = SelectionSet::from_parts(parts, primary) else {
            return Err(CursorError::NoMark);
        };
        self.windows[self.selected].selections = set.with_ring(ring);
        self.marking = None;
        Ok(())
    }
}

/// The rows from `a` to `b`, in order.
fn lines_between(a: usize, b: usize) -> RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}
