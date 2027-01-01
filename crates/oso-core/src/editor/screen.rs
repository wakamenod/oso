//! The rows a frame shows (ADR 0100, ADR 0104): each tiled window's, the selected one with a
//! preedit laid out in its line, and the preview's of the buffer a prompt previews, wrapped at
//! the preview's width while that buffer wraps; and the bytes each window shows, for the syntax
//! worker (ADR 0111).
//!
//! Must not depend on: `command`, `keymap` or the host's window.
//!
//! The preview's buffer is shown by no window, so the editor keeps its wrap (`wraps.rs`).

use std::ops::Range;

use super::{Editor, Preview};
use crate::buffer::BufferId;
use crate::display_map::wrap_map::RowHeights;
use crate::frame::{CellRect, FloatFamily, PixelGrid};
use crate::minibuffer::{Kind, Prompt};
use crate::window::{Rows, Screen, ScreenSource, Scroll, Window, WindowId};

impl Editor {
    /// The heights a window's rows of text are placed by (ADR 0246): the frame's cell's.
    pub(crate) fn row_heights(&self) -> RowHeights {
        self.frame.row_heights()
    }

    /// A cell's width and a scaled line's cell's, in whole physical pixels (ADR 0246): what
    /// [`motion::move_lines`](crate::motion::move_lines) carries a goal across lines of the
    /// two kinds by. 1 each until the host gives its grid.
    pub fn cell_widths(&self) -> [u32; 2] {
        let heights = self.row_heights();
        [heights.cell_width(false), heights.cell_width(true)]
    }

    /// Whether window `id` shows its row `row`, as its rows count them, a block's among them, or
    /// rows after it, by the frame's row heights (ADR 0246): a buffer that grew from `row` on
    /// needs a new frame only then. False for a window it does not have.
    pub fn reaches(&self, id: WindowId, row: usize) -> bool {
        (self.windows.iter())
            .position(|window| window.id() == id)
            .is_some_and(|index| self.reaches_at(index, row))
    }

    /// [`Editor::reaches`] for the window at `index`.
    pub(in crate::editor) fn reaches_at(&self, index: usize, row: usize) -> bool {
        let window = &self.windows[index];
        let display = self.shown(window).drawn();
        let (top, shown) = window.shown_rows(&display, self.row_heights());
        top.saturating_add(shown) > row
    }

    /// The physical pixels all rows of window `id` take, a block's and a scaled line's as tall as they
    /// are (ADR 0246). None for a window it does not have. O(1).
    pub fn rows_px(&self, id: WindowId) -> Option<usize> {
        let window = self.window_by_id(id)?;
        let display = self.shown(window).drawn();
        Some(window.rows(&display).px_count(self.row_heights()))
    }

    /// How many rows of the text of window `id`, a block's among them, are past the first `rows`
    /// rows of its text area, by the frame's row heights (ADR 0246): a picture takes the room of
    /// many rows, and one those show in part is past them. 0 for a window it does not have.
    pub fn rows_past(&self, id: WindowId, rows: usize) -> usize {
        (self.windows.iter())
            .find(|window| window.id() == id)
            .map_or(0, |window| {
                window.rows_past(&self.shown(window).drawn(), self.row_heights(), rows)
            })
    }

    /// The rows a frame shows of the tiled window, also beneath a prompt, into `out`: with the
    /// preedit laid out in its line while no prompt is open, as only then does it show there
    /// (ADR 0069, ADR 0072).
    pub fn screen(&self, out: &mut Screen) {
        self.screen_of(self.tiled_id(), out);
    }

    /// The rows a frame shows of the tiled window `id`, into `out`: with the preedit laid out
    /// in its line if it is the selected window and no prompt is open, nor isearch on, whose
    /// line shows it (ADR 0158), and none for a window that is not tiled (ADR 0112).
    pub fn screen_of(&self, id: WindowId, out: &mut Screen) {
        let Some((window, buffer, _)) = self.window_in_tree(id) else {
            out.clear();
            return;
        };
        // Not beneath a buffer float either, where keys go (ADR 0193). Or the completion
        // popup's preview, drawn as a preedit is (ADR 0238).
        let selected = id == self.windows[self.selected].id() && self.prompts.is_empty();
        let display = buffer.drawn();
        // What is composed in an open field shows there (ADR 0384).
        let selected = selected && window.rows(&display).open().is_none();
        let preedit = (self.inline_preedit())
            .or_else(|| self.completion_preview())
            .filter(|_| selected);
        window.screen_into((&display, preedit), self.row_heights(), out);
    }

    /// The rows a frame shows of `window`, a tiled window or a peek (ADR 0263), as its buffer's
    /// text lays them out, with no preedit, into `out`; none if it shows no buffer oso holds.
    pub fn window_screen_into(&self, window: &Window, out: &mut Screen) {
        match self.buffer(window.buffer()) {
            Some(buffer) => window.screen_into((&buffer.drawn(), None), self.row_heights(), out),
            None => out.clear(),
        }
    }

    /// The rows a frame draws of the tiled window `id`, into `out`: as [`Editor::screen_of`],
    /// or while `C-x b` previews behind it, the stand-in's rows of the selected buffer
    /// (ADR 0232). Only drawing reads these.
    pub fn drawn_screen_of(&self, id: WindowId, out: &mut Screen) {
        // A recent file's lines in its place (ADR 0232, PR B).
        if self.excerpt_screen(id, out) {
            return;
        }
        // `M-y`'s entry put in the window's buffer (ADR 0233, PR F).
        if self.insertion_screen(id, out) {
            return;
        }
        match self.preview_behind() {
            Some((behind, _)) if behind == id => match self.drawn_window(id) {
                Some((window, _, _)) => self.window_screen_into(window, out),
                None => out.clear(),
            },
            _ => self.screen_of(id, out),
        }
    }

    /// What each tiled window shows of its buffer, as the bytes of its rows in view, a buffer
    /// float's (ADR 0193) and a server's description at point, into `out`, which is emptied first: the syntax worker
    /// highlights these first (ADR 0111). A few seeks a window, with no row laid out.
    pub fn shown_ranges(&self, out: &mut Vec<(BufferId, Range<usize>)>) {
        out.clear();
        for window in &self.windows {
            if let Some((window, buffer, _)) = self.window_in_tree(window.id()) {
                out.push((window.buffer(), window.shown_bytes(&buffer.drawn())));
            }
        }
        // What `C-x b` shows behind its float, so that it is coloured too (ADR 0232).
        if let Some((window, buffer, _)) =
            (self.preview_behind()).and_then(|(id, _)| self.drawn_window(id))
        {
            out.push((window.buffer(), window.shown_bytes(&buffer.drawn())));
        }
        // A float that shows a buffer, its rows in view, while it shows (ADR 0193).
        if self.buffer_float_layout().is_some() {
            let window = &self.windows[self.selected];
            out.push((
                window.buffer(),
                window.shown_bytes(&self.shown(window).drawn()),
            ));
        }
        // A server's description at point, whole, as at most 64 KiB (ADR 0138).
        if let Some(shown) = self.hover()
            && let Some(buffer) = self.buffer(shown.buffer())
        {
            out.push((shown.buffer(), 0..buffer.text().len()));
        }
    }

    /// The tiled window's rows as its buffer's text alone lays them out, with no preedit, for
    /// what reads the text rather than draws it, as the dev socket does, which shows nothing of
    /// a composition.
    pub fn text_screen(&self, out: &mut Screen) {
        let (window, buffer) = self.tiled();
        window.screen_into((&buffer.drawn(), None), self.row_heights(), out);
    }

    /// The rows a frame shows of the innermost prompt's answer, its window's, with the preedit
    /// at its cursor, into `out`; none while no prompt is open (ADR 0072). An answer never
    /// wraps.
    pub fn prompt_screen(&self, out: &mut Screen) {
        if self.prompts.is_empty() {
            out.clear();
            return;
        }
        let window = &self.windows[self.selected];
        let display = self.shown(window).drawn();
        window.screen_into((&display, self.preedit.as_ref()), self.row_heights(), out);
    }

    /// Where the frame's cell `(0, 0)` is on the grid a float of `family` is drawn on under
    /// cards: that of the window its anchor's first cell is in (ADR 0298, ADR 0315). For the
    /// selected window's anchor, its own grid; for the editing area's or the tiled area's, the
    /// top-left window's, which every other window's is right of and below, so that a float
    /// across them stays inside the frame. A tell or card inside the buffer float is on the
    /// float's grid, that of [`Self::buffer_float_family`]. The frame's margin without cards.
    pub fn float_origin(&self, family: FloatFamily) -> [u32; 2] {
        let family = match family {
            FloatFamily::Tell | FloatFamily::Card if self.buffer_float_layout().is_some() => {
                self.buffer_float_family()
            }
            family => family,
        };
        let anchor = self.float_anchor(family);
        self.frame.origin_at(anchor.row, anchor.column)
    }

    /// As [`Self::float_origin`], for the grid [`Self::selected_region`] is on: the innermost
    /// prompt's anchor's while one is open, the buffer float's while it shows, and the selected
    /// tiled window's own otherwise. A float at point, the completion popup or a description,
    /// is drawn on it, so that it lines up with its cursor.
    pub fn selected_origin(&self) -> [u32; 2] {
        // A prompt on the echo row is on its grid (ADR 0315, Q7).
        if self.prompt_on_echo_row() {
            return self
                .frame
                .origin_at(self.frame.echo.row, self.frame.echo.column);
        }
        // One on the buffer float's first row is on the float's.
        if self.prompt_in_float() {
            return self.float_origin(self.buffer_float_family());
        }
        match (self.prompt_family(), self.buffer_float_layout()) {
            // One on a page's ask line is on the page's grid (ADR 0323).
            (Some(family), _) if !self.prompt_on_ask_line() => self.float_origin(family),
            (None, Some(_)) => self.float_origin(self.buffer_float_family()),
            _ => {
                let text = self.tiled_regions().text;
                self.frame.origin_at(text.row, text.column)
            }
        }
    }

    /// The family the innermost prompt is placed as, if one is open (ADR 0315): as
    /// [`Self::family_of`] says.
    fn prompt_family(&self) -> Option<FloatFamily> {
        self.prompts.last().map(|prompt| self.family_of(prompt))
    }

    /// `grid` on the grid of [`Self::selected_region`] under cards, at
    /// [`Self::selected_origin`] (ADR 0298).
    pub(super) fn selected_grid(&self, grid: PixelGrid) -> PixelGrid {
        if self.frame.cards().is_none() {
            return grid;
        }
        grid.with_origin(self.selected_origin())
    }

    /// The area the selected window is drawn in: the innermost prompt's answer while one is
    /// open, a buffer float's text while it shows (ADR 0193), and the tiled window's text area
    /// otherwise.
    pub(super) fn selected_region(&self) -> CellRect {
        match (self.prompt_layout(), self.buffer_float_layout()) {
            (Some(layout), _) => layout.input,
            (None, Some(regions)) => regions.inner,
            (None, None) => self.tiled_regions().text,
        }
    }

    /// The tiled window's rows as [`Editor::screen`] gives them, for tests.
    #[cfg(test)]
    pub(crate) fn screen_now(&self) -> Screen {
        let mut screen = Screen::default();
        self.screen(&mut screen);
        screen
    }

    /// The rows a frame shows of the buffer the innermost prompt previews, or of the excerpt a
    /// project's search previews, in the preview's region, into `out`; none while neither is
    /// previewed (ADR 0088, ADR 0114). A search's preview that does not wrap scrolls left as far
    /// as its match needs to show.
    pub fn preview_screen(&self, out: &mut Screen) {
        let Some(region) = self.prompt_layout().map(|layout| layout.regions.preview) else {
            out.clear();
            return;
        };
        match self.preview() {
            Some(Preview::Buffer { id, start, cursor }) => {
                let Some(buffer) = self.buffer(id) else {
                    out.clear();
                    return;
                };
                let display = buffer.drawn();
                let revision = buffer.revision();
                let wrap = self.preview_wrap_of(id, revision, region.columns);
                let left = if wrap.is_none() && self.previewing().is_some() {
                    Self::preview_left(&display, cursor, region.columns)
                } else {
                    0
                };
                let source = ScreenSource {
                    rows: Rows::new(&display, wrap.map(|wrap| (wrap, revision))),
                    scroll: Scroll { start, left },
                    size: region.view_size(),
                    seen: usize::MAX,
                    cursor,
                    heights: self.row_heights(),
                    vscroll: 0,
                };
                out.fill(source, &display, None);
            }
            Some(Preview::Excerpt { cursor, .. }) => {
                let Some((_, display, start)) = self.shown_excerpt() else {
                    out.clear();
                    return;
                };
                let left = Self::preview_left(&display, cursor, region.columns);
                let source = ScreenSource {
                    rows: Rows::new(&display, None),
                    scroll: Scroll { start, left },
                    size: region.view_size(),
                    seen: usize::MAX,
                    cursor,
                    heights: self.row_heights(),
                    vscroll: 0,
                };
                out.fill(source, &display, None);
            }
            _ => out.clear(),
        }
    }
}

impl Editor {
    /// The family `prompt` is placed as (ADR 0315): a completion for one that completes, a list
    /// for one that reads a date, a request for one an agent or a page asks with, an ask
    /// otherwise.
    pub(super) fn family_of(&self, prompt: &Prompt) -> FloatFamily {
        if prompt.candidates().is_some() {
            FloatFamily::Completion
        } else if matches!(prompt.kind, Kind::Date { .. }) {
            FloatFamily::List
        } else if prompt.from_agent() || self.prompt_source(prompt.id).is_some() {
            FloatFamily::Request
        } else {
            FloatFamily::Ask
        }
    }
}

#[cfg(test)]
mod tests;
