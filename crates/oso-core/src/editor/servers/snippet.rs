//! A snippet being filled in (ADR 0379): the stops of a text that went in, the cursors going from
//! one to the next, and when that ends.
//!
//! Must not depend on: `command` or `keymap`, or servers; it takes a text already read, with its
//! stops, whoever wrote it.
//!
//! - Going to a stop selects its text in the window, shown as a region, so that what is typed
//!   replaces it, as it does any region's text. An empty stop is a cursor alone. The region is a
//!   Shift motion's, so a plain motion hides it.
//! - The stops follow every edit of the buffer ([`stops`]). An edit elsewhere hides a window's
//!   regions; the stop's is then shown again.
//! - The stops not yet reached are framed in its window ([`Editor::snippet_cells`]). One alone on an empty
//!   line has its frame at the column the line gets once the cursor comes, worked out once an edit.
//! - Coming to a stop that is a choice opens the list of its values (`popup::choices`).
//! - A snippet that goes in at the stop of another is filled in first, and then the other goes on:
//!   they are a stack, the innermost last, at most [`MAX_NESTED`] deep and all in one window. Any
//!   other takes the place of them all. While another window or buffer is in front, or
//!   a prompt is open, it waits.
//! - With several cursors each has a copy, and a stop has a cursor at each of its places in all of
//!   them. The cursors that got no copy wait, and come back where the snippet ends and with `C-g`.
//! - It ends once no cursor is in its text, at its last stop, when an edit takes the edge of
//!   a stop, and when the buffer is read again; those inside it end with it, and the ones around it
//!   go on. A copy with no cursor in it ends alone.

mod filling;
mod stops;

use std::ops::Range;

use super::super::Editor;
use super::super::follow::clip_selections;
use crate::buffer::BufferId;
use crate::frame::{CellRect, stop_cells};
use crate::selection::{MAX_CURSORS, MarkActive, OffsetEdit, Selection};
use crate::window::{Screen, WindowId};

pub(in crate::editor) use filling::Filling;
use stops::Stops;

/// The most snippets being filled in inside one another.
const MAX_NESTED: usize = 4;

/// The most empty stops in view whose lines' columns are worked out after an edit.
const MAX_COLUMNS: usize = 64;

/// The most places of stops in all copies of a snippet. Each costs a search at every edit.
const MAX_PLACES: usize = 16_000;

/// One copy of a snippet that went in: the range it covers, and its stops, each its places in the
/// copy's text, in the order to go to them, the last where it ends.
pub(super) type Copy<'a> = (Range<usize>, &'a [Vec<Range<usize>>]);

/// Whether a snippet with `stops` can be filled in at `cursors` cursors at once: within
/// [`MAX_PLACES`], and with no more cursors at a stop than a window has.
pub(super) fn fills_at(stops: &[Vec<Range<usize>>], cursors: usize) -> bool {
    let (all, most) = stops::places(stops);
    all.saturating_mul(cursors) <= MAX_PLACES && most.saturating_mul(cursors) <= MAX_CURSORS
}

impl Editor {
    /// [`Editor::start_snippet_with`] and no choices.
    #[cfg(test)]
    pub(super) fn start_snippet(&mut self, copies: &[Copy<'_>]) -> Vec<OffsetEdit> {
        self.start_snippet_with(copies, &[])
    }

    /// Starts filling in the snippet that went in as `copies`, one or more and apart, of the selected
    /// window's buffer. The cursors go to the first stop. With only an empty end, they go there and
    /// nothing is left to fill in. At the stop of the one being filled in, that one goes on after it;
    /// elsewhere it takes its place. Returns the indentation it put in at blank lines.
    /// The stops that are a choice offer `choices`, by the stop, ascending.
    pub(super) fn start_snippet_with(
        &mut self,
        copies: &[Copy<'_>],
        choices: &[(usize, Vec<String>)],
    ) -> Vec<OffsetEdit> {
        let window = self.window();
        let (window, buffer) = (window.id(), window.buffer());
        let stops = (copies.iter()).map(|(whole, stops)| Stops::new(whole.clone(), stops));
        let mut stops: Vec<Stops> = stops.collect::<Option<_>>().unwrap_or_default();
        stops.sort_by_key(|stops| stops.whole().start);
        let inside = !copies.is_empty() && copies.iter().all(|(whole, _)| self.at_the_stop(whole));
        let mut filling = Filling::new(window, buffer, stops);
        filling.choices = choices.into();
        if !inside {
            for before in std::mem::take(&mut self.servers.filling) {
                if before.buffer == buffer && before.window == window {
                    filling.wait(before.waiting);
                }
            }
        }
        if filling.copies.is_empty() {
            return Vec::new();
        }
        // Each cursor that got a copy is at the end of it.
        let cursors = self.window().selections.iter().map(|one| one.cursor);
        filling.wait(cursors.filter(|&cursor| !filling.covers(cursor)).collect());
        let (wholes, over) = (filling.wholes(), filling.is_over());
        let to = if over {
            filling.ends()
        } else {
            filling.current()
        };
        if !over {
            self.servers.filling.push(filling);
        }
        self.come_to(&to, &wholes, !over)
    }

    /// The selected window's cursors that are in no copy of `filling`.
    fn strays(&self, filling: &Filling) -> Vec<usize> {
        (self.window().selections.iter())
            .map(|selection| selection.cursor)
            .filter(|&cursor| filling.copy_at(cursor).is_none())
            .collect()
    }

    /// Whether `range` of the selected window's buffer is in the stop the cursors are at.
    fn at_the_stop(&self, range: &Range<usize>) -> bool {
        (self.servers.filling.last())
            .is_some_and(|filling| self.snippet_in_front(filling) && filling.stop_holds(range))
    }

    /// Whether a snippet that goes in over `range` would be one too deep in others.
    pub(super) fn nests_too_deep(&self, range: &Range<usize>) -> bool {
        self.servers.filling.len() >= MAX_NESTED && self.at_the_stop(range)
    }

    /// Goes to `places` of the copies that cover `wholes`, the `current` stop of the one being filled
    /// in, or else where one ended. An empty one alone on a blank line gets its mode's indentation
    /// (ADR 0379), which is returned.
    fn come_to(
        &mut self,
        places: &[Range<usize>],
        wholes: &[Range<usize>],
        current: bool,
    ) -> Vec<OffsetEdit> {
        self.show_places(places, wholes);
        if !places.iter().all(Range::is_empty) {
            self.note_columns();
            if current {
                self.offer_choices();
            }
            return Vec::new();
        }
        let blanks = self.indent_blank_lines(wholes);
        // Not of the snippet around one that ended.
        if current
            && !blanks.is_empty()
            && let Some(filling) = self.servers.filling.last_mut()
        {
            filling.leave_blanks();
        }
        // An answer puts a snippet in with no command after it.
        self.note_columns();
        if current {
            self.offer_choices();
        }
        blanks
    }

    /// What the snippets being filled in in `buffer` cover.
    pub(super) fn filled_in(&self, buffer: BufferId) -> impl Iterator<Item = Range<usize>> {
        (self.servers.filling.iter())
            .filter(move |filling| filling.buffer == buffer)
            .flat_map(Filling::wholes)
    }

    /// Whether the keys that go between a snippet's stops act now: the selected window shows the
    /// one being filled in with its cursor in it, and no prompt is open.
    pub fn snippet_filling(&self) -> bool {
        (self.servers.filling.last()).is_some_and(|filling| {
            let cursor = self.window().selections.primary().cursor;
            self.snippet_in_front(filling) && filling.copy_at(cursor).is_some()
        })
    }

    fn snippet_in_front(&self, filling: &Filling) -> bool {
        let window = self.window();
        window.id() == filling.window
            && window.buffer() == filling.buffer
            && self.prompt().is_none()
    }

    /// The cells of the stops not yet reached of the snippets being filled in, in the text area of
    /// the window `id`, as `screen` shows it, into `out`, which is emptied first; those of an empty
    /// one have no columns, and are where its text would start. None in any other window.
    pub fn snippet_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        out.clear();
        let fillings = &self.servers.filling;
        let Some(filling) = fillings.last().filter(|one| one.window == id) else {
            return;
        };
        let Some((window, buffer, regions)) = self.window_in_tree(id) else {
            return;
        };
        if window.buffer() == filling.buffer {
            let display = buffer.drawn();
            let shown = window.shown_bytes(&display);
            // Each is in a current stop of the one around it, so none crosses another's.
            let mut ahead: Vec<_> = (fillings.iter())
                .flat_map(|filling| filling.ahead(&shown))
                .collect();
            ahead.sort_by_key(|stop| (stop.start, stop.end));
            let (at, columns) = &filling.columns;
            let known = *at == Some(buffer.revision());
            let indented = |stop: usize| {
                let found = columns.binary_search_by_key(&stop, |&(at, _)| at).ok();
                found.filter(|_| known).map_or(0, |found| columns[found].1)
            };
            stop_cells(regions.text, screen, &display, &ahead, indented, out);
        }
    }

    /// Goes to the snippet's next stop, its text selected, or past the last one to where the
    /// snippet ends, from where the one around it goes on. False with none to fill in.
    pub fn snippet_next(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let Some(mut filling) = self.servers.filling.pop() else {
            return false;
        };
        filling.wait(self.strays(&filling));
        let wholes = filling.wholes();
        if let Some(ends) = filling.next() {
            self.come_to(&ends, &wholes, false);
        } else {
            let places = filling.current();
            self.servers.filling.push(filling);
            self.come_to(&places, &wholes, true);
        }
        true
    }

    /// Goes to the snippet's stop before, its text selected. From the first one, to the start of the
    /// snippet and so back in the one around it, its text not selected, or with none around it to the
    /// first again. False with none to fill in.
    pub fn snippet_previous(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let Some(mut filling) = self.servers.filling.pop() else {
            return false;
        };
        filling.wait(self.strays(&filling));
        let wholes = filling.wholes();
        if filling.previous() || self.servers.filling.is_empty() {
            let places = filling.current();
            self.servers.filling.push(filling);
            self.come_to(&places, &wholes, true);
        } else {
            let starts: Vec<_> = (wholes.iter())
                .map(|whole| whole.start..whole.start)
                .collect();
            self.come_to(&starts, &wholes, false);
        }
        true
    }

    /// Ends filling in the snippet and those around it, their text and the cursors as they are but one
    /// in each copy, and hides the region. False with none to fill in.
    pub fn snippet_quit(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let fillings = std::mem::take(&mut self.servers.filling);
        self.come_back(&fillings);
        let window = self.current_mut().0;
        window.selections.set_mark_active(MarkActive::Inactive);
        true
    }

    /// Leaves one cursor in each copy of the outermost of `fillings`, which are over, and puts back
    /// those that waited.
    fn come_back(&mut self, fillings: &[Filling]) {
        let Some(outer) = fillings.first() else {
            return;
        };
        let (window, buffer) = self.current_mut();
        let selections = &mut window.selections;
        let primary = *selections.primary();
        let in_primary = outer.copy_at(primary.cursor);
        let mut kept = vec![primary];
        let mut before = None;
        for selection in selections.iter().filter(|one| **one != primary) {
            let copy = outer.copy_at(selection.cursor);
            if copy.is_none() || (copy != in_primary && copy != before) {
                kept.push(*selection);
            }
            before = copy;
        }
        let waiting = fillings.iter().flat_map(|filling| &filling.waiting);
        kept.extend(waiting.map(|&cursor| Selection::at(cursor)));
        if kept.len() != 1 || selections.len() != 1 {
            let display = buffer.display();
            selections.put(kept, 0);
            clip_selections(selections, &display, &[], false, None);
        }
    }

    /// After a command: a snippet ends once no cursor is in it, and so does a copy of it. The cursors
    /// that waited come back if the others are where the copies end.
    pub fn follow_snippet(&mut self) {
        let in_front = |filling| self.snippet_in_front(filling);
        if !self.servers.filling.last().is_some_and(in_front) {
            return;
        }
        let mut fillings = std::mem::take(&mut self.servers.filling);
        let mut cursors: Vec<usize> = Vec::new();
        cursors.extend(self.window().selections.iter().map(|one| one.cursor));
        while let Some(filling) = fillings.last_mut() {
            let ends = filling.are_ends(&cursors);
            if filling.keep_at(&cursors) {
                break;
            }
            let over = fillings.pop();
            if ends && fillings.is_empty() {
                self.come_back(over.as_slice());
            }
        }
        // Each copy of an inner one is in a copy of those around it.
        let around = fillings.len().saturating_sub(1);
        fillings[..around].iter_mut().for_each(|filling| {
            filling.keep_at(&cursors);
        });
        if let Some(filling) = fillings.last_mut() {
            let selections = &self.window().selections;
            filling.untouched &= selections.mark_active().is_active()
                && (selections.iter().map(Selection::range)).eq(filling.current());
            filling.hidden = false;
        }
        self.servers.filling = fillings;
        self.note_columns();
    }

    /// Works out the columns of the lines that the empty stops in view are alone on, if the buffer changed
    /// since the last time.
    pub(super) fn note_columns(&mut self) {
        let (window, buffer) = self.current();
        let Some(filling) = (self.servers.filling.last()).filter(|one| one.window == window.id())
        else {
            return;
        };
        let revision = buffer.revision();
        if filling.columns.0 == Some(revision) || window.buffer() != filling.buffer {
            return;
        }
        let rope = buffer.text();
        let alone = |at: usize| {
            (at == 0 || rope.byte_at(at - 1) == Some(b'\n'))
                && (at == rope.len() || rope.byte_at(at) == Some(b'\n'))
        };
        let shown = window.shown_bytes(&buffer.drawn());
        let mut stops: Vec<usize> = (self.servers.filling.iter())
            .flat_map(|filling| filling.ahead(&shown))
            .filter(|stop| stop.is_empty() && alone(stop.start))
            .map(|stop| stop.start)
            .take(MAX_COLUMNS)
            .collect();
        stops.sort_unstable();
        let columns = self.blank_line_columns(&stops);
        if let Some(filling) = self.servers.filling.last_mut() {
            filling.columns = (Some(revision), columns);
        }
    }

    /// Whether `selection`, of the selected window, is a stop's text as the cursor came to it, which
    /// a typed character replaces, an opener too.
    pub(in crate::editor) fn is_untouched_stop(&self, selection: &Selection) -> bool {
        (self.servers.filling.last()).is_some_and(|filling| {
            filling.untouched && self.snippet_in_front(filling) && filling.is_at(&selection.range())
        })
    }

    /// Puts a cursor of the selected window at the end of each of `places`, ascending, with its text
    /// selected if it has any, and nowhere else. The primary is the first in the one of `wholes` it was in.
    fn show_places(&mut self, places: &[Range<usize>], wholes: &[Range<usize>]) {
        let (window, buffer) = self.current_mut();
        let display = buffer.display();
        let selections = &mut window.selections;
        let before = *selections.primary();
        let copy = wholes.partition_point(|whole| whole.start <= before.cursor);
        let from = wholes
            .get(copy.saturating_sub(1))
            .map_or(0, |whole| whole.start);
        let primary = places.partition_point(|place| place.start < from);
        let primary = primary.min(places.len().saturating_sub(1));
        let selected = !places.iter().all(Range::is_empty);
        let put = places.iter().enumerate().map(|(index, place)| Selection {
            mark: if !place.is_empty() {
                Some(place.start)
            } else {
                before.mark.filter(|_| index == primary && !selected)
            },
            ..Selection::at(place.end)
        });
        selections.set_mark_active(MarkActive::Inactive);
        selections.put(put.collect(), primary);
        clip_selections(selections, &display, &[], false, None);
        if selected {
            selections.set_mark_active(MarkActive::Shifted);
        }
        if let Some(filling) = self.servers.filling.last_mut() {
            filling.untouched = selected;
            filling.hidden = false;
        }
    }

    /// Moves the snippets in `buffer` through an edit's `steps`: one it ends takes those inside it with
    /// it.
    pub(super) fn snippet_follows(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        let fillings = &mut self.servers.filling;
        if fillings
            .last()
            .is_none_or(|filling| filling.buffer != buffer)
        {
            return;
        }
        for edits in steps {
            let moves = stops::Moves::new(edits);
            if let Some(ended) = (fillings.iter_mut()).position(|one| !one.follow(&moves, edits)) {
                fillings.truncate(ended);
            }
        }
    }

    /// After an edit went in: selects the stop's text again if the edit was elsewhere, as an edit
    /// hides every region.
    pub(in crate::editor) fn show_stop_again(&mut self) {
        let Some(filling) = self.servers.filling.last() else {
            return;
        };
        if filling.hidden && self.snippet_in_front(filling) {
            let strays = self.strays(filling);
            let (places, wholes) = (filling.current(), filling.wholes());
            if let Some(filling) = self.servers.filling.last_mut() {
                filling.wait(strays);
            }
            self.show_places(&places, &wholes);
        }
    }

    /// `buffer` changed in a way the stops cannot follow: its snippets end.
    pub(in crate::editor) fn forget_snippet(&mut self, buffer: BufferId) {
        self.servers
            .filling
            .retain(|filling| filling.buffer != buffer);
    }
}

#[cfg(test)]
mod tests;
