//! A snippet being filled in (ADR 0379): the stops of a text that went in, the cursor going from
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
//! - The stops not yet reached are framed in its window ([`Editor::snippet_cells`]).
//! - A snippet that goes in at the stop of another is filled in first, and then the other goes on:
//!   they are a stack, the innermost last, at most [`MAX_NESTED`] deep and all in one window. Any
//!   other takes the place of them all. While another window or buffer is in front, or
//!   a prompt is open, it waits.
//! - It ends once the cursor is out of its text, at its last stop, when an edit takes the edge of
//!   a stop, and when the buffer is read again; those inside it end with it, and the ones around it
//!   go on.

mod stops;

use std::fmt;
use std::ops::Range;

use super::super::Editor;
use super::super::follow::clip_selections;
use crate::buffer::BufferId;
use crate::frame::{CellRect, stop_cells};
use crate::selection::{MarkActive, OffsetEdit, Selection};
use crate::window::{Screen, WindowId};

use stops::{Next, Stops};

/// The most snippets being filled in inside one another.
const MAX_NESTED: usize = 4;

/// A snippet being filled in. `Debug` says nothing of its text.
pub(in crate::editor) struct Filling {
    window: WindowId,
    buffer: BufferId,
    stops: Stops,
    /// The current stop's text is selected as when the cursor came to it.
    untouched: bool,
    /// An edit elsewhere hid that selection.
    hidden: bool,
}

impl fmt::Debug for Filling {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Filling").finish_non_exhaustive()
    }
}

impl Editor {
    /// Starts filling in the snippet that went in over `whole` of the selected window's buffer, its
    /// `stops` ranges of its text in the order to go to them, the last where it ends. The cursor
    /// goes to the first. With only an empty end, it goes there and nothing is left to fill in. At the
    /// stop of the one being filled in, that one goes on after it; elsewhere it takes its place.
    pub(super) fn start_snippet(&mut self, whole: Range<usize>, stops: &[Range<usize>]) {
        if !self.at_the_stop(&whole) {
            self.servers.filling.clear();
        }
        let window = self.window();
        let (window, buffer) = (window.id(), window.buffer());
        let Some(stops) = Stops::new(whole, stops) else {
            return;
        };
        let (first, from) = (stops.current(), stops.start());
        if !(stops.at_last() && first.is_empty()) {
            self.servers.filling.push(Filling {
                window,
                buffer,
                stops,
                untouched: false,
                hidden: false,
            });
        }
        self.come_to(first, from);
    }

    /// Whether `range` of the selected window's buffer is in the stop the cursor is at.
    fn at_the_stop(&self, range: &Range<usize>) -> bool {
        (self.servers.filling.last()).is_some_and(|filling| {
            let stop = filling.stops.current();
            self.snippet_in_front(filling) && stop.start <= range.start && range.end <= stop.end
        })
    }

    /// Whether a snippet that goes in over `range` would be one too deep in others.
    pub(super) fn nests_too_deep(&self, range: &Range<usize>) -> bool {
        self.servers.filling.len() >= MAX_NESTED && self.at_the_stop(range)
    }

    /// Goes to `stop` of the snippet that starts at `from`. An empty one alone on a blank line gets
    /// its mode's indentation (ADR 0379).
    fn come_to(&mut self, stop: Range<usize>, from: usize) {
        let empty = stop.is_empty();
        // Not where a snippet inside this one ended.
        let current =
            (self.servers.filling.last()).is_some_and(|filling| filling.stops.current() == stop);
        self.show_stop(stop);
        if empty
            && self.indent_blank_line(from)
            && current
            && let Some(filling) = self.servers.filling.last_mut()
        {
            filling.stops.leave_blanks();
        }
    }

    /// Whether the keys that go between a snippet's stops act now: the selected window shows the
    /// one being filled in with its cursor in it, and no prompt is open.
    pub fn snippet_filling(&self) -> bool {
        (self.servers.filling.last()).is_some_and(|filling| {
            self.snippet_in_front(filling)
                && filling
                    .stops
                    .holds(self.window().selections.primary().cursor)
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
            // Each is in the current stop of the one around it, so none crosses another's.
            let mut ahead: Vec<_> = (fillings.iter())
                .flat_map(|filling| filling.stops.ahead())
                .collect();
            ahead.sort_by_key(|stop| (stop.start, stop.end));
            stop_cells(regions.text, screen, &buffer.drawn(), &ahead, out);
        }
    }

    /// Goes to the snippet's next stop, its text selected, or past the last one to where the
    /// snippet ends, from where the one around it goes on. False with none to fill in.
    pub fn snippet_next(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let Some(filling) = self.servers.filling.last_mut() else {
            return false;
        };
        let from = filling.stops.start();
        let stop = match filling.stops.next() {
            Next::Stop(stop) => stop,
            Next::End(at) => {
                self.servers.filling.pop();
                at..at
            }
        };
        self.come_to(stop, from);
        true
    }

    /// Goes to the snippet's stop before, its text selected. From the first one, to the start of the
    /// snippet and so back in the one around it, its text not selected, or with none around it to the
    /// first again. False with none to fill in.
    pub fn snippet_previous(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let Some(filling) = self.servers.filling.last_mut() else {
            return false;
        };
        let (from, before) = (filling.stops.start(), filling.stops.previous());
        let first = filling.stops.current();
        let stop = match before {
            None if self.servers.filling.len() > 1 => {
                self.servers.filling.pop();
                from..from
            }
            None => first,
            Some(stop) => stop,
        };
        self.come_to(stop, from);
        true
    }

    /// Ends filling in the snippet and those around it, their text and the cursor as they are, and hides the region.
    /// False with none to fill in.
    pub fn snippet_quit(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        self.servers.filling.clear();
        let window = self.current_mut().0;
        window.selections.set_mark_active(MarkActive::Inactive);
        true
    }

    /// After a command: a snippet ends once the cursor is out of it.
    pub fn follow_snippet(&mut self) {
        let in_front = |filling| self.snippet_in_front(filling);
        if !self.servers.filling.last().is_some_and(in_front) {
            return;
        }
        let cursor = self.window().selections.primary().cursor;
        while (self.servers.filling.last()).is_some_and(|filling| !filling.stops.holds(cursor)) {
            self.servers.filling.pop();
        }
        let Some(filling) = self.servers.filling.last() else {
            return;
        };
        let selections = &self.window().selections;
        let selected = selections.mark_active().is_active()
            && selections.primary().range() == filling.stops.current();
        if let Some(filling) = self.servers.filling.last_mut() {
            filling.untouched &= selected;
            filling.hidden = false;
        }
    }

    /// Whether `selection`, of the selected window, is a stop's text as the cursor came to it, which
    /// a typed character replaces, an opener too.
    pub(in crate::editor) fn is_untouched_stop(&self, selection: &Selection) -> bool {
        (self.servers.filling.last()).is_some_and(|filling| {
            filling.untouched
                && self.snippet_in_front(filling)
                && filling.stops.current() == selection.range()
        })
    }

    /// Puts the selected window's one cursor at the end of `stop`, with its text selected if it has
    /// any.
    fn show_stop(&mut self, stop: Range<usize>) {
        let (window, buffer) = self.current_mut();
        let display = buffer.display();
        let selections = &mut window.selections;
        selections.set_mark_active(MarkActive::Inactive);
        selections.keep_primary();
        selections.update(|selection| {
            selection.move_to(stop.end);
            if !stop.is_empty() {
                selection.mark = Some(stop.start);
            }
            Ok::<(), ()>(())
        });
        clip_selections(selections, &display, &[], false, None);
        let selected = !stop.is_empty();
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
            let ended = fillings.iter_mut().position(|filling| {
                let Some(touched) = filling.stops.follow(edits) else {
                    return true;
                };
                filling.untouched &= !touched;
                filling.hidden = filling.untouched;
                false
            });
            if let Some(ended) = ended {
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
            let stop = filling.stops.current();
            self.show_stop(stop);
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
