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
//! - There is one snippet at a time, in one window. While another window or buffer is in front, or
//!   a prompt is open, it waits.
//! - It ends once the cursor is out of its text, at its last stop, when an edit takes the edge of
//!   a stop, when the buffer is read again, and when another starts.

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

/// The snippet being filled in. `Debug` says nothing of its text.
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
    /// goes to the first. With only an empty end, it goes there and nothing is left to fill in.
    pub(super) fn start_snippet(&mut self, whole: Range<usize>, stops: &[Range<usize>]) {
        self.servers.filling = None;
        let window = self.window();
        let (window, buffer) = (window.id(), window.buffer());
        let Some(stops) = Stops::new(whole, stops) else {
            return;
        };
        let (first, from) = (stops.current(), stops.start());
        if !(stops.at_last() && first.is_empty()) {
            self.servers.filling = Some(Filling {
                window,
                buffer,
                stops,
                untouched: false,
                hidden: false,
            });
        }
        self.come_to(first, from);
    }

    /// Goes to `stop` of the snippet that starts at `from`. An empty one alone on a blank line gets
    /// its mode's indentation (ADR 0379).
    fn come_to(&mut self, stop: Range<usize>, from: usize) {
        let empty = stop.is_empty();
        self.show_stop(stop);
        if empty
            && self.indent_blank_line(from)
            && let Some(filling) = &mut self.servers.filling
        {
            filling.stops.leave_blanks();
        }
    }

    /// Whether the keys that go between a snippet's stops act now: the selected window shows the
    /// one being filled in with its cursor in it, and no prompt is open.
    pub fn snippet_filling(&self) -> bool {
        (self.servers.filling.as_ref()).is_some_and(|filling| {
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

    /// The cells of the stops not yet reached of the snippet being filled in, in the text area of
    /// the window `id`, as `screen` shows it, into `out`, which is emptied first; those of an empty
    /// one have no columns, and are where its text would start. None in any other window.
    pub fn snippet_cells(&self, id: WindowId, screen: &Screen, out: &mut Vec<CellRect>) {
        out.clear();
        let Some(filling) = (self.servers.filling.as_ref()).filter(|one| one.window == id) else {
            return;
        };
        let Some((window, buffer, regions)) = self.window_in_tree(id) else {
            return;
        };
        if window.buffer() == filling.buffer {
            let ahead = filling.stops.ahead();
            stop_cells(regions.text, screen, &buffer.drawn(), &ahead, out);
        }
    }

    /// Goes to the snippet's next stop, its text selected, or past the last one to where the
    /// snippet ends. False with none to fill in.
    pub fn snippet_next(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let Some(filling) = &mut self.servers.filling else {
            return false;
        };
        let from = filling.stops.start();
        let stop = match filling.stops.next() {
            Next::Stop(stop) => stop,
            Next::End(at) => {
                self.servers.filling = None;
                at..at
            }
        };
        self.come_to(stop, from);
        true
    }

    /// Goes to the snippet's stop before, its text selected, or to the first again. False with none
    /// to fill in.
    pub fn snippet_previous(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        let Some(filling) = &mut self.servers.filling else {
            return false;
        };
        let (from, stop) = (filling.stops.start(), filling.stops.previous());
        self.come_to(stop, from);
        true
    }

    /// Ends filling in the snippet, its text and the cursor as they are, and hides the region.
    /// False with none to fill in.
    pub fn snippet_quit(&mut self) -> bool {
        if !self.snippet_filling() {
            return false;
        }
        self.servers.filling = None;
        let window = self.current_mut().0;
        window.selections.set_mark_active(MarkActive::Inactive);
        true
    }

    /// After a command: the snippet ends once the cursor is out of it.
    pub fn follow_snippet(&mut self) {
        let Some(filling) = &self.servers.filling else {
            return;
        };
        if !self.snippet_in_front(filling) {
            return;
        }
        if !self.snippet_filling() {
            self.servers.filling = None;
            return;
        }
        let selections = &self.window().selections;
        let selected = selections.mark_active().is_active()
            && selections.primary().range() == filling.stops.current();
        if let Some(filling) = &mut self.servers.filling {
            filling.untouched &= selected;
            filling.hidden = false;
        }
    }

    /// Whether `selection`, of the selected window, is a stop's text as the cursor came to it, which
    /// a typed character replaces, an opener too.
    pub(in crate::editor) fn is_untouched_stop(&self, selection: &Selection) -> bool {
        (self.servers.filling.as_ref()).is_some_and(|filling| {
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
        if let Some(filling) = &mut self.servers.filling {
            filling.untouched = selected;
            filling.hidden = false;
        }
    }

    /// Moves the snippet in `buffer` through an edit's `steps`.
    pub(super) fn snippet_follows(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        let Some(filling) = &mut self.servers.filling else {
            return;
        };
        if filling.buffer != buffer {
            return;
        }
        for edits in steps {
            let Some(touched) = filling.stops.follow(edits) else {
                self.servers.filling = None;
                return;
            };
            filling.untouched &= !touched;
            filling.hidden = filling.untouched;
        }
    }

    /// After an edit went in: selects the stop's text again if the edit was elsewhere, as an edit
    /// hides every region.
    pub(in crate::editor) fn show_stop_again(&mut self) {
        let Some(filling) = &self.servers.filling else {
            return;
        };
        if filling.hidden && self.snippet_in_front(filling) {
            let stop = filling.stops.current();
            self.show_stop(stop);
        }
    }

    /// `buffer` changed in a way the stops cannot follow: its snippet ends.
    pub(in crate::editor) fn forget_snippet(&mut self, buffer: BufferId) {
        if (self.servers.filling.as_ref()).is_some_and(|filling| filling.buffer == buffer) {
            self.servers.filling = None;
        }
    }
}

#[cfg(test)]
mod tests;
