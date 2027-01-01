//! Lining up the fields of the tables that windows show (ADR 0384, step 3): which lines, and when.
//!
//! Must not depend on: `command` or `keymap`, or threads: the host measures a whole text.
//!
//! - The lines in view and [`AROUND`] above and below them are lined up, with those that hold a cursor. What
//!   follows a cursor or draws a frame asks for it first, so that no line shows before it is.
//! - The names of the columns stay over a view that is past them: the first row of its text is theirs then,
//!   and the text starts under it, so that all that counts rows from the text counts right.
//! - Going up or down a table goes by what shows, so that a cursor stays in its column.

use std::ops::Range;

use crate::buffer::BufferId;
use crate::display_map::{DisplayPoint, DisplaySnapshot};
use crate::editor::Editor;
use crate::editor::aids::line_band;
use crate::frame::CellRect;
use crate::selection::SelectionSet;
use crate::sum_tree::Bias;
use crate::window::{Screen, Scroll, ViewSize, Window, WindowId};

/// How many lines are lined up above and below those in view.
const AROUND: usize = 4;

/// The fewest rows of a window's text that give one to the names of the columns.
const FEWEST_ROWS: usize = 4;

/// The most lines that hold a cursor and are lined up out of view.
const MOST_CURSORS: usize = 64;

impl Editor {
    /// Lines up the tables that windows show, where they are not, and keeps the names of their columns over
    /// those that are past them. Whether that changed what shows.
    pub fn line_up_tables(&mut self) -> bool {
        let mut changed = self.line_up_and(None);
        for index in 0..self.tiled_count() {
            changed |= self.keep_names(index);
        }
        changed
    }

    /// The line of the names of the columns that may stay over the text of the window at `index`, a table's
    /// with [`FEWEST_ROWS`] at least.
    pub(in crate::editor) fn names_of(&self, index: usize) -> Option<usize> {
        let window = self.windows.get(index)?;
        let regions = self.frame.regions(window.id())?;
        let rows = regions.text.rows + regions.names.rows;
        (rows >= FEWEST_ROWS)
            .then(|| self.buffer(window.buffer())?.names_line())
            .flatten()
    }

    /// Keeps the names of the columns over the text of the window at `index` once its view is past them, or
    /// gives their row back. Whether its rows changed.
    pub(in crate::editor) fn keep_names(&mut self, index: usize) -> bool {
        let stay = self.names_of(index).is_some_and(|names| {
            let window = &self.windows[index];
            window.top_row(&self.shown(window).drawn()) > names
        });
        self.windows[index].set_names_stay(stay);
        let id = self.windows[index].id();
        let changed = self.frame.set_names(id, stay);
        if let Some(regions) = self.frame.regions(id).filter(|_| changed) {
            let view = regions.text.view_size();
            let room = self.sessions.docks.room_of(id);
            let window = &mut self.windows[index];
            window.set_size(view);
            window.set_seen(view.rows.saturating_sub(room));
        }
        changed
    }

    /// As the frame is laid out: gives the names that stayed over a window's text their row again, so that
    /// its view is no taller for a moment.
    pub(in crate::editor) fn lay_out_names(&mut self) {
        for index in 0..self.tiled_count() {
            if self.windows[index].names_stay() {
                let stay = self.names_of(index).is_some();
                self.frame.set_names(self.windows[index].id(), stay);
                self.windows[index].set_names_stay(stay);
            }
        }
    }

    /// The cells of the names of the columns in the text of the window `id`, as `screen` shows it, while they
    /// are in view there, for the band behind them.
    pub fn names_cells(&self, id: WindowId, screen: &Screen) -> Option<CellRect> {
        let names = self.names_of(self.tiled_window_index(id)?)?;
        line_band(names, self.frame.regions(id)?.text, screen)
    }

    /// The row of the window `id` that stays over its text, laid out as `screen`, which it fills in, and the
    /// line that it is: none while the names of its table's columns are in the text.
    pub fn names_screen(&self, id: WindowId, screen: &mut Screen) -> Option<usize> {
        let index = self.tiled_window_index(id)?;
        let regions = self.frame.regions(id).filter(|it| it.names.rows > 0)?;
        let names = self.names_of(index)?;
        let (window, buffer) = (&self.windows[index], self.shown(&self.windows[index]));
        let start = buffer.text().line_start(names);
        let mut alone = Window::new(id, window.buffer());
        alone.set_size(ViewSize::new(1, regions.text.columns));
        let left = window.scroll().left;
        let top = Scroll { start, left };
        alone.restore_positions(SelectionSet::new(start), top, &buffer.drawn());
        self.window_screen_into(&alone, screen);
        Some(names)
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
            lines.extend(buffer.names_line().map(|line| line..line + 1));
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
        // Once the columns are where they show.
        changed | self.lay_out_open_fields()
    }

    /// The selected window's buffer as it is drawn, if it shows as a table, with the lines `n` lines from
    /// each cursor lined up: what going up and down reads, so that it keeps to a column.
    pub fn table_to_move_in(&mut self, n: isize) -> Option<DisplaySnapshot> {
        self.current().1.shows_table().then(|| {
            // It goes out of an open field.
            if n != 0 {
                self.windows[self.selected].open_field_mut().start = None;
            }
            self.line_up_and(Some(n));
            self.current().1.drawn()
        })
    }
}

/// Where a view goes whose top row goes from `top` to `next`, in a table whose columns' `names` may stay over
/// its text: a row more where it goes past them, as they take one then, and a row less back, so that what
/// shows moves by as many rows as it was told.
pub(in crate::editor) fn past_names(names: Option<usize>, top: usize, next: usize) -> usize {
    match names {
        Some(names) if top <= names && next > names => next + 1,
        Some(names) if top > names && next <= names + 1 => next.saturating_sub(1),
        _ => next,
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
pub(super) mod tests;
