//! Lining up the fields of the tables that windows show (ADR 0384, step 3): which lines, and when.
//!
//! Must not depend on: `command` or `keymap`, or threads: the host measures a whole text.
//!
//! - The lines in view and [`AROUND`] above and below them are lined up, with those that hold a cursor. What
//!   follows a cursor or draws a frame asks for it first, so that no line shows before it is.
//! - Going up or down a table goes by what shows, so that a cursor stays in its column.

use std::ops::Range;

use crate::buffer::BufferId;
use crate::display_map::{DisplayPoint, DisplaySnapshot};
use crate::editor::Editor;
use crate::sum_tree::Bias;

/// How many lines are lined up above and below those in view.
const AROUND: usize = 4;

/// The most lines that hold a cursor and are lined up out of view.
const MOST_CURSORS: usize = 64;

impl Editor {
    /// Lines up the tables that windows show, where they are not. Whether that changed what shows.
    pub fn line_up_tables(&mut self) -> bool {
        self.line_up_and(None)
    }

    /// As [`Self::line_up_tables`], with the lines `away` lines from the selected window's cursors too.
    fn line_up_and(&mut self, away: Option<isize>) -> bool {
        let mut wanted: Vec<(BufferId, Vec<Range<usize>>)> = Vec::new();
        let selected = self.window().id();
        for window in &self.windows {
            let id = window.buffer();
            let Some(buffer) = self.buffer(id) else {
                continue;
            };
            if !buffer.shows_table() && !buffer.has_padding() {
                continue;
            }
            let (display, text) = (buffer.display(), buffer.text());
            let line = |row: usize| match row < display.row_count() {
                true => {
                    let at = display.display_point_to_offset(DisplayPoint::new(row, 0), Bias::Left);
                    text.offset_to_point(at).row
                }
                false => text.line_count(),
            };
            let top = window.scroll().start.min(text.len());
            let top = display.offset_to_display_point(top).row;
            let in_view = line(top.saturating_sub(AROUND))..line(top + window.size().rows + AROUND);
            let mut lines = Vec::from([in_view]);
            let cursors = window.selections.iter().take(MOST_CURSORS);
            for row in cursors.map(|selection| text.offset_to_point(selection.cursor).row) {
                lines.push(row..row + 1);
                if let Some(away) = away.filter(|_| window.id() == selected) {
                    let to = row.saturating_add_signed(away).min(text.line_count() - 1);
                    lines.push(to..to + 1);
                }
            }
            match wanted.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, all)) => all.extend(lines),
                None => wanted.push((id, lines)),
            }
        }
        let mut changed = false;
        for (id, lines) in wanted {
            let lines = merged(lines);
            let all = lines.first().map_or(0, |first| first.start)
                ..lines.last().map_or(0, |last| last.end);
            changed |= self.change_hints(id, all, |buffer| buffer.line_up(&lines));
        }
        changed
    }

    /// The selected window's buffer as it is drawn, if it shows as a table, with the lines `n` lines from
    /// each cursor lined up: what going up and down reads, so that it keeps to a column.
    pub fn table_to_move_in(&mut self, n: isize) -> Option<DisplaySnapshot> {
        self.current().1.shows_table().then(|| {
            self.line_up_and(Some(n));
            self.current().1.drawn()
        })
    }
}

/// `lines` in order, those that meet or touch as one.
fn merged(mut lines: Vec<Range<usize>>) -> Vec<Range<usize>> {
    lines.sort_by_key(|lines| lines.start);
    let mut all: Vec<Range<usize>> = Vec::with_capacity(lines.len());
    for lines in lines {
        match all.last_mut() {
            Some(last) if lines.start <= last.end => last.end = last.end.max(lines.end),
            _ => all.push(lines),
        }
    }
    all
}

#[cfg(test)]
mod tests;
