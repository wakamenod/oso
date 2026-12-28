//! Editing a list of search results (ADR 0368, "Editing"): the found lines' own text becomes the
//! only text that takes typing, and a line edited can be given its text back.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files; nothing here changes
//! a file.
//!
//! - Each found line that shows whole has a field (`buffer::Fields`), its text. So no edit changes a
//!   heading or a number, or adds, takes away or joins lines, and a line of the list's text stays
//!   the found line it was.
//! - The list keeps its text while it is edited: a search that runs as the editing begins stops,
//!   and none is asked for.
//! - A list with changes not applied counts as modified: killing it and an exit ask, and a restart
//!   refuses.

use std::sync::atomic::Ordering;

use super::super::Editor;
use super::{List, ListOf};
use crate::buffer::{Buffer, BufferId, Fields, Mode, Replacement};
use crate::frame::CellRect;
use crate::window::{Screen, WindowId};

/// Which changed lines are given their text back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GiveBack {
    All,
    /// Those the selected window's regions touch, or without one, its cursors.
    Region,
}

/// Why a list's commands that change its text wait.
pub(super) const EDITED: &str = "The list has changes not applied";

impl Editor {
    /// Makes the found lines of the selected window's list the only text that takes typing, with
    /// an undo history of their own.
    ///
    /// # Errors
    ///
    /// Why they are not, to say.
    pub fn edit_results(&mut self) -> Result<(), &'static str> {
        let list = self.shown_results()?;
        let id = list.buffer;
        if self.results_editing(id) {
            return Err("The list is being edited already");
        }
        if !list.filled {
            return Err("Still searching");
        }
        let (_, buffer) = self.current();
        let fields = super::applying::fields_of(&list.rows, buffer.text());
        if list.rows.editable().next().is_none() {
            return Err("No line here can be edited");
        }
        // A search that runs would put other lines under what is typed.
        list.live.fetch_add(1, Ordering::Relaxed);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.set_fields(Some(fields));
            buffer.mark_saved(buffer.content_id());
        }
        Ok(())
    }

    /// Whether `id` is a list whose lines are being edited.
    pub fn results_editing(&self, id: BufferId) -> bool {
        self.buffer(id).is_some_and(editing)
    }

    /// The lists edited and not back at their text.
    pub fn results_unapplied(&self) -> impl Iterator<Item = (BufferId, &Buffer)> {
        (self.results.lists.iter())
            .filter_map(|list| Some((list.buffer, self.buffer(list.buffer)?)))
            .filter(|(_, buffer)| unapplied(buffer))
    }

    /// How many lines of the selected window's list read otherwise than they were found. Linear in
    /// the lines.
    ///
    /// # Errors
    ///
    /// The window shows no list being edited, to say.
    pub fn results_changed(&self) -> Result<usize, &'static str> {
        self.edited_results().map(changed_lines)
    }

    /// Gives lines of the selected window's list their text back, as one edit that undo takes back,
    /// and how many.
    ///
    /// # Errors
    ///
    /// Why none is, to say.
    pub fn give_back_results(&mut self, which: GiveBack) -> Result<usize, &'static str> {
        let buffer = self.edited_results()?;
        let id = self.window().buffer();
        let text = buffer.text();
        let touched: Vec<(usize, usize)> = (self.window().selections.iter())
            .map(|selection| {
                let shown = self.window().selections.mark_active().is_active();
                let range = if shown {
                    selection.range()
                } else {
                    selection.cursor..selection.cursor
                };
                let first = text.offset_to_point(range.start).row;
                let last = text.offset_to_point(range.end).row;
                // A region that ends at a line's start does not touch that line.
                let short = last > first && text.line_start(last) == range.end;
                (first, last - usize::from(short))
            })
            .collect();
        let of = |line: usize| {
            which == GiveBack::All
                || (touched.iter()).any(|&(first, last)| (first..=last).contains(&line))
        };
        let fields = buffer.fields().ok_or("The list is not being edited")?;
        let mut differences = fields.differences(text);
        let all = differences.len();
        differences.retain(|difference| of(difference.changed.line));
        if differences.is_empty() {
            return Err(match which {
                GiveBack::All => "No line was changed",
                GiveBack::Region => "No changed line here",
            });
        }
        let edits: Vec<Replacement<'_>> = (differences.iter())
            .flat_map(|difference| &difference.back)
            .map(|(range, text)| Replacement {
                range: range.clone(),
                text,
            })
            .collect();
        // Inside the fields, so it is applied whole.
        (self.apply_edits(id, &edits)).map_err(|_| "The lines could not be given back")?;
        // With no line left changed, nothing is at stake, so nothing asks about it.
        if differences.len() == all
            && let Some(buffer) = self.buffer_mut(id)
        {
            buffer.mark_saved(buffer.content_id());
        }
        Ok(differences.len())
    }

    /// Ends the editing of the selected window's list, each changed line given its text back. Its
    /// undo history is gone.
    ///
    /// # Errors
    ///
    /// The window shows no list being edited, to say.
    pub fn leave_results_editing(&mut self) -> Result<(), &'static str> {
        self.edited_results()?;
        let id = self.window().buffer();
        let typed = self.buffer(id).is_some_and(unapplied);
        self.stop_results_editing(id);
        let found = (self.results.lists.iter())
            .find(|list| list.buffer == id)
            .and_then(|list| list.found.clone());
        // Whole, as no undo is kept of it: O(1), however many lines changed.
        if let Some((text, highlights)) = found.filter(|_| typed) {
            self.put_results_text(id, text, highlights);
            self.follow_buffer_windows(id);
        }
        Ok(())
    }

    /// The band behind each row of window `id`, as `screen` shows it, whose line was changed in a
    /// list being edited, into `out`.
    pub fn results_changed_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        out.clear();
        let buffer = (self.window_by_id(id)).and_then(|window| self.buffer(window.buffer()));
        let (Some(buffer), Some(regions)) =
            (buffer.filter(|buffer| editing(buffer)), self.regions(id))
        else {
            return;
        };
        let Some(fields) = buffer.fields() else {
            return;
        };
        let text = buffer.text();
        for (index, row) in screen.in_view(regions.text.rows).iter().enumerate() {
            let line = text.offset_to_point(row.start).row;
            if row.block.is_none() && fields.line_differs(text, line) {
                out.push(CellRect {
                    row: regions.text.row + index,
                    rows: 1,
                    ..regions.text
                });
            }
        }
    }

    /// The list being edited that the selected window shows.
    fn edited_results(&self) -> Result<&Buffer, &'static str> {
        self.shown_results()?;
        let (_, buffer) = self.current();
        (editing(buffer).then_some(buffer)).ok_or("The list is not being edited")
    }

    /// Whether a line of the list in `id` reads otherwise than it was found. Linear in the lines, if
    /// something was typed.
    pub(super) fn results_differ(&self, id: BufferId) -> bool {
        (self.buffer(id).filter(|buffer| unapplied(buffer)))
            .is_some_and(|buffer| changed_lines(buffer) > 0)
    }

    /// Ends the editing of the list in `id`, if it is edited, its text as it is.
    pub(super) fn stop_results_editing(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id).filter(|buffer| editing(buffer)) {
            buffer.set_fields(None);
            buffer.mark_saved(buffer.content_id());
        }
    }

    /// Has the list in `id` take no typing: it has fields, but none that takes some.
    pub(super) fn hold_list(&mut self, id: BufferId) {
        if let Some(buffer) = self.buffer_mut(id) {
            let none = Fields::at_columns(buffer.text(), std::iter::empty());
            buffer.set_fields(Some(none));
        }
    }

    /// Whether the list in `id` is still at `revision`, and still has the fields of an edited one.
    pub(super) fn results_unmoved(&self, id: BufferId, revision: u64) -> bool {
        self.results_editing(id)
            && (self.buffer(id)).is_some_and(|list| list.revision() == revision)
    }

    /// The list of `of` at `root`, if it has one.
    pub(super) fn results_of(&self, root: &std::path::Path, of: ListOf<'_>) -> Option<BufferId> {
        let ours = |list: &&List| list.is_of(root, of) && self.buffer(list.buffer).is_some();
        (self.results.lists.iter())
            .find(ours)
            .map(|list| list.buffer)
    }
}

fn editing(buffer: &Buffer) -> bool {
    buffer.mode() == Mode::SearchResults && buffer.has_fields()
}

/// How many of its found lines read otherwise than they were found.
fn changed_lines(buffer: &Buffer) -> usize {
    (buffer.fields()).map_or(0, |fields| fields.changed(buffer.text()).len())
}

/// Whether `buffer` is a list with something typed and not taken back. O(1), so a line typed back
/// by hand still counts.
fn unapplied(buffer: &Buffer) -> bool {
    editing(buffer) && buffer.is_modified()
}

#[cfg(test)]
mod tests;
