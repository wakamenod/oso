//! The floating terminal's copy in the float (ADR 0268, step 1): copy mode entered from the
//! floating terminal shows the copy in the same float, at its place and size, and leaving shows
//! the terminal there again. The window beneath is not touched.
//!
//! Must not depend on: the host's terminals or keys; the host shows and drops the copy, and
//! keeps what agents read of it at its terminal's (ADR 0203).
//!
//! - The float's window stays, and only the buffer it shows changes, so a prompt open over it
//!   keeps closing onto it.
//! - While it shows a copy, it is a window keys and text commands act in, as a tiled one: its
//!   regions are the float's text area, and the region, isearch's matches and a jump's labels
//!   are drawn in it.
//! - A command that selects another window, or shows another buffer in the window beneath,
//!   closes it; the host then drops the copy.
//! - A float of text to read (`reading`) is a window keys act in as the copy's is, and is left
//!   as it is.

use super::{BufferFloat, FloatRefused, Shows};
use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::frame::{CellRect, FloatFamily, FloatPlace, WindowRegions, buffer_float_regions};
use crate::window::WindowId;

impl Editor {
    /// Shows the terminal or terminal's copy `buffer` in the buffer float at `place` (ADR 0268):
    /// in the window of the float open, in place of the floating terminal or its copy, which
    /// keeps its window and the window beneath, and moves to `place`; with no such float open,
    /// in a new float, as [`Editor::open_terminal_float`] opens one. Selected unless a prompt or
    /// a search is open. A terminal's copy is not withheld from agents here: it follows its
    /// terminal, as the host keeps it.
    ///
    /// # Errors
    ///
    /// [`FloatRefused::NoBuffer`] for a buffer that is gone, and [`FloatRefused::NotTerminal`]
    /// for one that is neither a terminal's nor a terminal's copy.
    pub fn show_in_terminal_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
    ) -> Result<(), FloatRefused> {
        let Some(shown) = self.buffer(buffer) else {
            return Err(FloatRefused::NoBuffer);
        };
        let shows = if shown.is_terminal() {
            Shows::Terminal
        } else if shown.mode() == Mode::TerminalCopy && shown.is_internal() {
            Shows::TerminalCopy
        } else {
            return Err(FloatRefused::NotTerminal);
        };
        let open = (self.buffer_float)
            .filter(|float| matches!(float.shows, Shows::Terminal | Shows::TerminalCopy));
        let (Some(float), Some(index)) = (open, self.buffer_float_index()) else {
            self.open_float(buffer, place, shows, FloatFamily::View);
            return Ok(());
        };
        self.show_in_open_float((float, index), buffer, (place, shows));
        Ok(())
    }

    /// Shows `buffer`, which the caller checked, in the window of the open `float`, at `index`, in
    /// place of what it shows, as `shows`, and moves it to `place`. It keeps its window, the window
    /// beneath and its family.
    pub(super) fn show_in_open_float(
        &mut self,
        (float, index): (BufferFloat, usize),
        buffer: BufferId,
        (place, shows): (FloatPlace, Shows),
    ) {
        if self.windows[index].buffer() != buffer {
            // A search keeps to the buffer it began in (ADR 0082).
            self.isearch_leave();
            self.replace_abandon();
            let _ = self.windows[index].show(buffer);
        }
        let len = self.buffer(buffer).map_or(0, |shown| shown.text().len());
        let revision = self
            .buffer(buffer)
            .map_or(0, crate::buffer::Buffer::revision);
        self.buffer_float = Some(BufferFloat {
            buffer,
            place,
            revision,
            at_end: len == 0,
            shows,
            beneath_shows: self.beneath_shows(float.beneath),
            ..float
        });
        self.relayout_buffer_float();
        if self.nothing_over_float() {
            self.selected = index;
        }
        self.follow_window(index);
    }

    /// The buffer float's window, while it shows a terminal's copy (ADR 0268) or text to read
    /// (ADR 0193).
    pub(in crate::editor) fn text_float(&self) -> Option<WindowId> {
        let float = self.buffer_float.as_ref()?;
        float.shows.takes_keys().then_some(float.window)
    }

    /// The index of [`Editor::text_float`]'s window while keys act in it: it is selected, or a
    /// prompt opened from it is open over it.
    pub(in crate::editor) fn text_float_keys(&self) -> Option<usize> {
        let window = self.text_float()?;
        let index = self.window_index(window)?;
        let keys = match self.prompts.first() {
            Some(outermost) => outermost.beneath == window,
            None => self.selected == index,
        };
        keys.then_some(index)
    }

    /// The regions of [`Editor::text_float`]'s window, if it is `id`: its text area alone, no
    /// gutter, status row or divider (ADR 0268).
    pub(in crate::editor) fn text_float_regions(&self, id: WindowId) -> Option<WindowRegions> {
        let float = self.buffer_float.as_ref()?;
        if !float.shows.takes_keys() || float.window != id {
            return None;
        }
        let text = buffer_float_regions(self.float_anchor(float.family), float.place).inner;
        Some(WindowRegions::bare(CellRect { columns: 0, ..text }, text))
    }

    /// What the tiled window `beneath` shows, for [`Editor::text_float`]'s float, which closes
    /// once it shows another buffer (ADR 0268).
    fn beneath_shows(&self, beneath: WindowId) -> Option<BufferId> {
        self.window_by_id(beneath)
            .map(crate::window::Window::buffer)
    }

    /// Whether a command left [`Editor::text_float`]'s float (ADR 0268): it selected another
    /// window with nothing over the float, once that had the keys, or showed another buffer in the window beneath. Closing it is
    /// the caller's.
    pub(super) fn left_text_float(&self, float: &BufferFloat, index: usize) -> bool {
        if !float.shows.takes_keys() {
            return false;
        }
        let elsewhere = float.taken && self.nothing_over_float() && self.selected != index;
        elsewhere || self.beneath_shows(float.beneath) != float.beneath_shows
    }
}

#[cfg(test)]
mod tests;
