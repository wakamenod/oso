//! A float that shows a buffer (ADR 0193): a window of its own over the tiled ones, showing
//! one internal buffer its owner writes, the floating terminal (ADR 0202), or a web page's
//! buffer, as the calendar's (ADR 0253), at a place and a size the owner gives.
//!
//! Must not depend on: `command` or `keymap`, or the host's window; the host's keys and
//! commands open and close it, and its owner writes its buffer as any internal buffer's.
//!
//! - Its window goes after the tiled ones and before the prompts' in [`Editor::windows`], so
//!   [`Editor::tiled`] is the window beneath it, which the modeline and `get-state` speak of.
//!   While it shows it is the selected window, so its buffer's keys and motion work there.
//! - One at a time: opening another replaces it. Never a file's buffer but a picture's, a
//!   prompt's, or one that may hold secrets; the agent channel never reads the one it shows. A terminal shows
//!   only through [`Editor::open_terminal_float`], under a terminal's own rules: what it reads
//!   and withholds is the terminal's, and a password prompt in it keeps it open (ADR 0202).
//!   A page shows only through [`Editor::open_page_float`]: its buffer is withheld already,
//!   and the host puts the page's view over the float's text (ADR 0253). The floating
//!   terminal's copy shows only through [`Editor::show_in_terminal_float`], in its terminal's
//!   place, and takes the keys a tiled window does (ADR 0268, in `copy`), as a float of text to
//!   read does, a test's results or an answer (in `reading`). A picture's file
//!   shows only through [`Editor::open_picture_float`], in image-mode (ADR 0325, in `picture`).
//! - Its place and size are fixed from the moment it opens ([`FloatPlace`]): they follow the
//!   frame, never the text.
//! - While a prompt, isearch, a jump or query-replace is open it is hidden, but for a prompt on
//!   its own first row (in `narrowing`), and it comes back as it was once they close: a prompt opened from it has it as the window beneath, and one
//!   opened under a prompt or a search waits under them, selected once they are gone. A menu,
//!   which is the dispatcher's, hides it where the host draws.
//! - Text that comes while its cursor is at the end takes the cursor to the new end, as a
//!   process buffer's window follows its output, however the owner writes it.

use std::fmt;

use super::Editor;
use super::follow::Selected;
use crate::buffer::{BufferId, Replacement};
use crate::frame::{
    Bound, CellRect, FloatFamily, FloatPlace, FloatRegions, WindowRegions, buffer_float_regions,
};
use crate::selection::SelectionSet;
use crate::syntax::{Highlight, Highlights, Splice};
use crate::window::{Screen, ViewSize, WindowId};

/// The longest text an append wraps the rows of within the budget; past it, the rows in view
/// at the new end take it all.
const EDIT_WRAPS: usize = 16 * 1024;

/// The fewest rows a call's questions keep beside their float's padding; with fewer, they take the
/// padding's too.
const LEAST_ASKED: usize = 3;

/// Why a buffer float did not open. Nothing changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatRefused {
    /// No buffer has that id.
    NoBuffer,
    /// The buffer is not an internal buffer its owner writes: a file's, a terminal's, or one
    /// the editor shows by rules of its own, as a prompt's, `*Messages*`, a native session's,
    /// a review's or a listing.
    NotInternal,
    /// The buffer may hold secrets.
    Secret,
    /// [`Editor::open_terminal_float`] was given a buffer that is not a terminal's (ADR 0202).
    NotTerminal,
    /// [`Editor::open_page_float`] was given a buffer that is not a web page's (ADR 0253).
    NotPage,
    /// [`Editor::open_picture_float`] was given a buffer that is not in image-mode (ADR 0325).
    NotPicture,
}

impl fmt::Display for FloatRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoBuffer => "No such buffer",
            Self::NotInternal => "Only an internal buffer shows in a float",
            Self::Secret => "A buffer that may hold secrets shows in no float",
            Self::NotTerminal => "Only a terminal shows in the floating terminal",
            Self::NotPage => "Only a web page shows in a page's float",
            Self::NotPicture => "Only a picture shows in a picture's float",
        })
    }
}

impl std::error::Error for FloatRefused {}

/// The buffer float open, hidden or not.
#[derive(Clone, Copy, Debug)]
pub(super) struct BufferFloat {
    window: WindowId,
    buffer: BufferId,
    /// The tiled window it came from, which closing it selects again.
    beneath: WindowId,
    place: FloatPlace,
    /// The family whose anchor it is placed in: a view's, or a request's (ADR 0310).
    family: FloatFamily,
    /// The buffer's revision when it was last fitted, and whether its cursor was at the end.
    revision: u64,
    at_end: bool,
    /// What kind of buffer it shows.
    shows: Shows,
    /// What the window beneath showed when it last took a terminal's copy (ADR 0268), or text to
    /// read.
    beneath_shows: Option<BufferId>,
    /// Whether it was selected since it opened: one that opened under a search waits for it to
    /// end, and no command left it.
    taken: bool,
}

/// What kind of buffer the buffer float shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shows {
    /// An internal buffer its owner writes: a list, or a call's questions.
    Internal,
    /// An internal buffer of text to read, which motion, the region and isearch act in (ADR
    /// 0193, "A float of text to read").
    Reading,
    /// A terminal (ADR 0202), which a password prompt does not close.
    Terminal,
    /// A web page's buffer (ADR 0253), withheld from agents from the start.
    Page,
    /// A picture's file in image-mode (ADR 0325).
    Picture,
    /// The floating terminal's copy (ADR 0268), which keys and text commands act in, and which
    /// follows its terminal for agents and a password prompt, as the host keeps it.
    TerminalCopy,
}

impl BufferFloat {
    /// Its window's name.
    pub(super) fn window(&self) -> WindowId {
        self.window
    }

    /// The tiled window beneath it.
    pub(super) fn beneath(&self) -> WindowId {
        self.beneath
    }

    /// Makes `id` the tiled window beneath it.
    pub(super) fn set_beneath(&mut self, id: WindowId) {
        self.beneath = id;
    }
}

impl Editor {
    /// Shows the internal buffer `buffer` in a float at `place` over the tiled windows, in
    /// place of any float open, and selects it unless a prompt or a search is open, under which
    /// it waits until they close. Its buffer is withheld from the agent channel from now on.
    ///
    /// Its owner writes the buffer as any internal buffer's; a write that does not end in
    /// [`Editor::follow_cursor`], as [`Editor::set_internal_text`] does, is followed after the
    /// next command, or once the host calls it.
    ///
    /// # Errors
    ///
    /// [`FloatRefused`] for a buffer that is gone, not internal text, or may hold secrets.
    pub fn open_buffer_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
    ) -> Result<(), FloatRefused> {
        let Some(shown) = self.buffer(buffer) else {
            return Err(FloatRefused::NoBuffer);
        };
        if !shown.is_internal() || shown.is_terminal() || self.editor_shows_itself(buffer) {
            return Err(FloatRefused::NotInternal);
        }
        if shown.is_secret() {
            return Err(FloatRefused::Secret);
        }
        if let Some(shown) = self.buffer_mut(buffer) {
            shown.withhold_from_agents();
        }
        let shows = self.shows_of(buffer);
        self.open_float(buffer, place, shows, FloatFamily::View);
        Ok(())
    }

    /// Shows the internal buffer `buffer` in a float at `place` over the window it is about, as
    /// [`Editor::open_buffer_float`] shows one, but placed in a request's anchor
    /// ([`FloatFamily::Request`]): a native session's questions float (ADR 0310). The window
    /// selected as it opens is the one beneath it, which it is about.
    ///
    /// # Errors
    ///
    /// As [`Editor::open_buffer_float`]'s.
    pub fn open_request_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
    ) -> Result<(), FloatRefused> {
        self.open_buffer_float(buffer, place)?;
        if let Some(float) = self.buffer_float.as_mut() {
            float.family = FloatFamily::Request;
        }
        self.relayout_buffer_float();
        Ok(())
    }

    /// Shows the terminal `buffer` in the buffer float at `place`, the floating terminal
    /// (ADR 0202), in place of any float open, as [`Editor::open_buffer_float`] shows a
    /// buffer, and selected unless a prompt or a search is open. Its keys go to the terminal's
    /// program, as in a tiled window; the host sizes its PTY to the float. Nothing about the
    /// buffer changes: a terminal's own rules say what agents read of it, and a password prompt
    /// in it keeps the float open. Opened again at another place, it moves at once.
    ///
    /// # Errors
    ///
    /// [`FloatRefused::NoBuffer`] for a buffer that is gone, and [`FloatRefused::NotTerminal`]
    /// for one that is not a terminal's.
    pub fn open_terminal_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
    ) -> Result<(), FloatRefused> {
        let Some(shown) = self.buffer(buffer) else {
            return Err(FloatRefused::NoBuffer);
        };
        if !shown.is_terminal() {
            return Err(FloatRefused::NotTerminal);
        }
        self.open_float(buffer, place, Shows::Terminal, FloatFamily::View);
        Ok(())
    }

    /// Shows the web page `buffer` in the buffer float at `place`, as the calendar shows
    /// (ADR 0253), in place of any float open, as [`Editor::open_buffer_float`] shows a buffer,
    /// and selected unless a prompt or a search is open. The host puts the page's view over the
    /// float's text and gives the page its keys. Nothing about the buffer changes: a page's
    /// buffer is withheld from agents from the start. Opened again at another place, it moves
    /// at once.
    ///
    /// # Errors
    ///
    /// [`FloatRefused::NoBuffer`] for a buffer that is gone, and [`FloatRefused::NotPage`] for
    /// one that is not a web page's.
    pub fn open_page_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
    ) -> Result<(), FloatRefused> {
        let Some(shown) = self.buffer(buffer) else {
            return Err(FloatRefused::NoBuffer);
        };
        if !shown.is_page() {
            return Err(FloatRefused::NotPage);
        }
        self.open_float(buffer, place, Shows::Page, FloatFamily::View);
        Ok(())
    }

    /// Opens the float on `buffer`, which the caller checked, in place of any open.
    fn open_float(
        &mut self,
        buffer: BufferId,
        place: FloatPlace,
        shows: Shows,
        family: FloatFamily,
    ) {
        let Some(shown) = self.buffer(buffer) else {
            return;
        };
        let (len, revision) = (shown.text().len(), shown.revision());
        self.close_buffer_float();
        // It takes the keys, as a prompt does, so what a key opened at point goes.
        self.close_hover();
        self.close_completion_popup();
        let beneath = self.tiled_id();
        let beneath_shows = self
            .window_by_id(beneath)
            .map(crate::window::Window::buffer);
        let mut window = self.new_window(buffer);
        let id = window.id();
        window.set_size(Self::float_view(&buffer_float_regions(
            self.float_anchor(family),
            place,
        )));
        let at = self.tiled_count();
        self.windows.insert(at, window);
        if self.selected >= at {
            self.selected += 1;
        }
        self.buffer_float = Some(BufferFloat {
            window: id,
            buffer,
            beneath,
            place,
            family,
            revision,
            at_end: len == 0,
            shows,
            beneath_shows,
            taken: self.nothing_over_float(),
        });
        // A prompt open over the tiled window now closes onto the float.
        if let Some(outermost) = self.prompts.first_mut() {
            outermost.beneath = id;
        }
        if self.nothing_over_float() {
            self.selected = at;
        }
        self.follow_window(at);
    }

    /// Closes the buffer float, if one is open, and selects the tiled window beneath it again
    /// if it was selected, with the prompt on its first row. Its buffer stays, its owner's.
    pub fn close_buffer_float(&mut self) {
        self.leave_float_prompt();
        self.leave_float_search();
        let Some(float) = self.buffer_float.take() else {
            return;
        };
        let Some(index) = self.window_index(float.window) else {
            return;
        };
        let was_selected = self.selected == index;
        self.windows.remove(index);
        if self.selected > index {
            self.selected -= 1;
        }
        if let Some(outermost) = self.prompts.first_mut()
            && outermost.beneath == float.window
        {
            outermost.beneath = float.beneath;
        }
        if was_selected {
            // The first window is always tiled.
            self.selected = self.window_index(float.beneath).unwrap_or(0);
        }
    }

    /// The buffer the float shows, while one is open, hidden or not.
    pub fn buffer_float(&self) -> Option<BufferId> {
        self.buffer_float.map(|float| float.buffer)
    }

    /// The family the buffer float is placed as, whose anchor and grid it is on (ADR 0315): a
    /// request's for a call's questions (ADR 0310), a view's for any other float and while none
    /// is open.
    pub fn buffer_float_family(&self) -> FloatFamily {
        self.buffer_float
            .map_or(FloatFamily::View, |float| float.family)
    }

    /// Scrolls the buffer float by `rows` view rows, toward the end for more than 0, as the
    /// wheel scrolls a tiled window ([`Editor::scroll_view`]); its cursor stays in view. Says whether it moved: never while it is
    /// hidden or none is open.
    pub fn scroll_buffer_float(&mut self, rows: isize) -> bool {
        if self.buffer_float_layout().is_none() {
            return false;
        }
        // As the wheel scrolls a tiled window, its last row no higher than the bottom.
        self.wheel_at(self.selected, rows)
    }

    /// Where the buffer float goes, while one shows: none while it is hidden. A menu hides it
    /// too, which the host knows of.
    pub fn buffer_float_layout(&self) -> Option<FloatRegions> {
        let float = self.buffer_float.as_ref()?;
        // A search beneath it keeps the window beneath selected; one in it keeps it shown.
        let shown = self.prompts.is_empty() && self.windows[self.selected].id() == float.window;
        shown.then(|| self.buffer_float_cells(float))
    }

    /// Where `float` goes in its anchor, shown or not. A call's questions keep the rows of padding
    /// their title and keys are on as they scroll (ADR 0353), and show two fewer of their own for
    /// them, down to [`LEAST_ASKED`]; any other float gives the padding up first.
    fn buffer_float_cells(&self, float: &BufferFloat) -> FloatRegions {
        let anchor = self.float_anchor(float.family);
        let regions = buffer_float_regions(anchor, float.place);
        let padded = |regions: &FloatRegions| regions.inner.row > regions.outer.row;
        let FloatPlace::Centred { columns, rows } = float.place else {
            return regions;
        };
        if float.family != FloatFamily::Request || padded(&regions) {
            return regions;
        }
        // The text took the room of one of the two rows, or of both.
        let fewer = |by| {
            let max = regions.inner.rows.checked_sub(by)?;
            let rows = Bound {
                max,
                least: rows.least.min(max),
                ..rows
            };
            let kept = buffer_float_regions(anchor, FloatPlace::Centred { columns, rows });
            (max >= LEAST_ASKED && padded(&kept)).then_some(kept)
        };
        fewer(1).or_else(|| fewer(2)).unwrap_or(regions)
    }

    /// The buffer float's window `id`, the buffer it shows and its regions, its text area
    /// alone, while it shows an internal buffer its owner writes and is selected: where the
    /// region a drag selected in it is drawn (ADR 0269). `None` for any other window, and for
    /// the floating terminal, a page or a terminal's copy, which have their own.
    pub(in crate::editor) fn float_region_window(
        &self,
        id: WindowId,
    ) -> Option<(
        &crate::window::Window,
        &crate::buffer::Buffer,
        WindowRegions,
    )> {
        let float = self.buffer_float.as_ref()?;
        if float.shows != Shows::Internal || float.window != id {
            return None;
        }
        let text = self.buffer_float_layout()?.inner;
        let window = self.window_by_id(id)?;
        let regions = WindowRegions::bare(CellRect { columns: 0, ..text }, text);
        Some((window, self.shown(window), regions))
    }

    /// The rows the buffer float shows, into `out`; none while it is hidden or none is open.
    pub fn buffer_float_screen(&self, out: &mut Screen) {
        let Some((window, buffer, _)) = self.buffer_float_shown() else {
            out.clear();
            return;
        };
        window.screen_into((&buffer.drawn(), None), self.row_heights(), out);
    }

    /// Adds `text` at the end of the internal buffer `id`, with `runs` laid over it as lengths
    /// and highlights in a buffer whose mode the host highlights, as `*jejeje*`'s; the text
    /// before keeps its own. Only the end is spliced, so a write costs what it adds, never the
    /// whole text: O(log n) and the new text's length, with no undo record. A cursor at the end
    /// goes to the new end; one elsewhere stays, as in a process buffer. Nothing happens to a
    /// buffer that is not internal, a terminal's, or one the editor shows by rules of its own.
    pub fn append_internal_text(
        &mut self,
        id: BufferId,
        text: &str,
        runs: &[(usize, Option<Highlight>)],
    ) {
        if text.is_empty() || self.editor_shows_itself(id) {
            return;
        }
        let Some(buffer) = (self.buffer(id)).filter(|b| b.is_internal() && !b.is_terminal()) else {
            return;
        };
        let end = buffer.text().len();
        let edits = [Replacement {
            range: end..end,
            text,
        }];
        let Some(staged) = buffer.stage_internal(&edits) else {
            return;
        };
        // A region shown in a float of text to read stays as it is (ADR 0193).
        let selected = match self.float_region_shown(id) {
            true => Selected::Kept,
            false => Selected::Logged,
        };
        let moved = self.moved_selections(
            id,
            &staged.display(),
            staged.steps(),
            staged.changed(),
            selected,
        );
        // A short write spends the wraps' budget on its own rows in the float; a long one
        // leaves it to the rows in view at the new end, as a native session's does.
        let budget = self.gather_wrap_budget();
        let float = (self.buffer_float_index())
            .filter(|&index| self.windows[index].buffer() == id && text.len() <= EDIT_WRAPS)
            .and_then(|index| self.windows[index].wrap_map_mut());
        match float {
            Some(wrap) => wrap.give_budget(budget),
            None => self.wrap_pool = budget,
        }
        let views = self.moved_views(id, &staged.drawn(), staged.steps(), staged.rewrap());
        // Nothing past this point can panic part way.
        if let Some(buffer) = self.buffer_mut(id) {
            let mut highlights = (buffer.take_generated_highlights())
                .filter(|highlights| highlights.len() == end)
                .unwrap_or_else(|| Highlights::new(end));
            buffer.commit_internal(staged);
            highlights.splice(&[Splice {
                start: end,
                old_len: 0,
                new_len: text.len(),
            }]);
            highlights.replace(end..end + text.len(), runs.iter().copied());
            // A buffer the host does not highlight takes none, and they are dropped.
            let _ = buffer.set_generated_highlights(highlights);
        }
        for (index, set) in moved {
            self.windows[index].selections = set;
        }
        self.commit_views(id, views);
        self.pass_wrap_budget(self.selected);
        if self.window().buffer() == id {
            self.follow_cursor();
        }
    }

    /// Whether `id` is an internal buffer the editor shows by rules of its own, which a float
    /// would break: a prompt's, `*Messages*`, the list of copies, a native session's, a docked
    /// window's, a review's or a listing.
    fn editor_shows_itself(&self, id: BufferId) -> bool {
        self.prompts.iter().any(|prompt| prompt.buffer == id)
            || id == self.messages_buffer
            || Some(id) == self.copies_buffer
            || self
                .buffer(id)
                .is_some_and(crate::buffer::Buffer::is_native_session)
            || self.docked_buffer(id)
            || self.review_of(id).is_some()
            || self.listing(id).is_some()
    }

    /// The index of the buffer float's window, while one is open.
    pub(super) fn buffer_float_index(&self) -> Option<usize> {
        let float = self.buffer_float.as_ref()?;
        self.window_index(float.window)
    }

    /// Whether nothing that keeps the buffer float from being selected is open: a prompt, or
    /// isearch, a jump or query-replace in the window beneath.
    fn nothing_over_float(&self) -> bool {
        self.prompts.is_empty()
            && self.isearch.is_none()
            && self.jump.is_none()
            && self.replace().is_none()
    }

    /// The size of the float's window: its text's cells, at least one.
    fn float_view(regions: &FloatRegions) -> ViewSize {
        ViewSize::new(regions.inner.rows.max(1), regions.inner.columns.max(1))
    }

    /// Gives the float's window the size its place takes in the frame laid out now.
    pub(super) fn relayout_buffer_float(&mut self) {
        let (Some(float), Some(index)) = (self.buffer_float, self.buffer_float_index()) else {
            return;
        };
        let size = self.buffer_float_view(&float);
        self.windows[index].set_size(size);
        if index != self.selected {
            self.follow_window(index);
        }
    }

    /// Brings the buffer float in step after a command or a write, before the selected window
    /// follows its cursor: it closes once its buffer is gone or, but for a terminal's (ADR 0202)
    /// or its copy's (ADR 0268), may hold secrets, or once a command left a terminal's copy or
    /// text to read in it; it is selected again once nothing hides it, and its cursor goes to
    /// the end of new text if it was at the end before.
    pub(super) fn fit_buffer_float(&mut self) {
        let (Some(float), Some(index)) = (self.buffer_float, self.buffer_float_index()) else {
            self.buffer_float = None;
            return;
        };
        let Some(buffer) = self
            .buffer(float.buffer)
            .filter(|buffer| {
                matches!(float.shows, Shows::Terminal | Shows::TerminalCopy) || !buffer.is_secret()
            })
            .filter(|_| self.windows[index].buffer() == float.buffer)
            .filter(|_| !self.left_text_float(&float, index))
        else {
            self.close_buffer_float();
            return;
        };
        let (len, revision) = (buffer.text().len(), buffer.revision());
        if self.nothing_over_float() && self.selected != index {
            self.selected = index;
        }
        let window = &mut self.windows[index];
        let region = window.selections.mark_active().is_active();
        let follows = !(region && float.shows == Shows::Reading);
        let before = window.selections.primary().cursor;
        if revision != float.revision && float.at_end && follows && before != len {
            window.selections = SelectionSet::new(len);
        }
        let at_end = window.selections.primary().cursor == len;
        let taken = self.nothing_over_float();
        if let Some(kept) = self.buffer_float.as_mut() {
            kept.taken |= taken;
            kept.revision = revision;
            kept.at_end = at_end;
        }
    }
}

#[cfg(test)]
mod asked_tests;
mod copy;
mod narrowing;
mod picture;
mod reading;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod wrap_tests;
