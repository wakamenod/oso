//! A place's preview in the window behind a list's float, as consult's jump previews (ADR 0233):
//! `C-.`, `M-g i` and `M-s l` draw the window's buffer at the selected row's place as the
//! selection moves, with a hollow cursor there, the place's line in hl-line's face and
//! `M-s l`'s matches in isearch's. Only drawing reads it: the window keeps its cursors, mark and
//! view, so `C-g` has nothing to put back.
//!
//! Must not depend on: the host's window, threads or I/O.
//!
//! - The view is the window's own while it shows the place, else the place's line halfway down,
//!   as Emacs recentres a point that left the window.
//! - A buffer that may hold secrets, or one not judged yet, is never drawn: the window draws its
//!   own, where it is.
//! - Nor is the text of a float of text to read, which agents never see, in the window beneath it
//!   (ADR 0193).
//! - While a search's first rows are on their way, the last place stays, so that each key does
//!   not show the window's own place for a moment.
//! - `consult-goto-line`'s prompt (`M-g M-g`, PR D) shows the line typed, at its start or at
//!   `line:column`, with line numbers in the gutter while it reads. Until a line is typed the
//!   window shows its own place with them; other text says [`ENTER_NUMBER`].

use super::{StandIn, Target, regions_with, wrap_as};
use crate::buffer::BufferId;
use crate::editor::aids::line_band;
use crate::editor::{Editor, MatchCells, Preview};
use crate::frame::{self, CellRect, FrameSize};
use crate::minibuffer::{self, Kind, PromptError, PromptId};
use crate::rope::Rope;
use crate::selection::SelectionSet;
use crate::window::{self, Recenter, Screen, Scroll, Window, WindowId};

/// What `consult-goto-line`'s prompt says of text that names no line, as consult does.
const ENTER_NUMBER: &str = "Enter a number.";

impl Editor {
    /// Opens `consult-goto-line`'s prompt, which says `label` and keeps its answers in the
    /// history `history`: the window behind it shows the line typed (ADR 0233).
    ///
    /// # Errors
    ///
    /// [`PromptError::TooDeep`] with as many prompts open as may be. Nothing changes.
    pub fn open_line_prompt(
        &mut self,
        label: &str,
        history: &'static str,
    ) -> Result<PromptId, PromptError> {
        let id = self.open_prompt(
            label,
            Kind::Text {
                history: Some(history),
            },
        )?;
        self.behind.prompt = Some(id);
        self.behind.line = Some(id);
        self.fit_behind();
        Ok(id)
    }

    /// Where the answer `typed` of `consult-goto-line` goes in the selected window's buffer:
    /// the start of its line, from 1, or `line:column` characters into it, as consult reads
    /// them. A line past the last goes to the last, and a column past the line's end to its end.
    /// `None` for text that names no line.
    pub fn typed_line_offset(&self, typed: &str) -> Option<usize> {
        line_offset(self.current().1.text(), typed)
    }

    /// Whether the innermost prompt is `consult-goto-line`'s.
    fn reads_line(&self) -> bool {
        let innermost = self.prompt().map(crate::minibuffer::Prompt::id);
        innermost.is_some() && innermost == self.behind.line
    }

    /// What the prompt `id`, which reads `kind`, says of `typed` if it refuses it as its answer
    /// and stays open: text that is no number in a number's prompt, or that names no line in
    /// `consult-goto-line`'s (ADR 0233).
    pub(in crate::editor) fn answer_refused(
        &self,
        id: PromptId,
        kind: Kind,
        typed: &str,
    ) -> Option<&'static str> {
        if matches!(kind, Kind::Number { .. }) && minibuffer::parse_number(typed).is_none() {
            return Some("Not a number");
        }
        (self.behind.line == Some(id) && parse_line(typed).is_none()).then_some(ENTER_NUMBER)
    }

    /// Whether the innermost prompt lists places it shows behind its float: `C-.`'s marks,
    /// `M-g i`'s definitions or `M-s l`'s lines, or reads a line, as `consult-goto-line`.
    fn lists_places(&self) -> bool {
        let innermost = self.prompt().map(crate::minibuffer::Prompt::id);
        let listed = self.place_list.as_ref().map(|list| list.prompt);
        self.previews_behind()
            && ((innermost.is_some() && listed == innermost)
                || self.searches_lines()
                || self.reads_line())
    }

    /// The place `consult-goto-line`'s answer names in the tiled window's buffer, or the
    /// window's own cursor until it names one, which then says [`ENTER_NUMBER`] if anything is
    /// typed.
    fn typed_line_place(&mut self) -> Option<(BufferId, usize)> {
        let prompt = self.prompt()?;
        let typed = self.buffer(prompt.buffer())?.text().to_string();
        let said = prompt.message().is_some();
        let window = self.tiled().0;
        let (id, cursor) = (window.buffer(), window.selections.primary().cursor);
        let at = line_offset(self.buffer(id)?.text(), &typed);
        if at.is_none() && !typed.is_empty() && !said {
            self.say_in_prompt(ENTER_NUMBER.into(), false);
        }
        Some((id, at.unwrap_or(cursor)))
    }

    /// Brings the stand-in in step with the selected row's place, and gives whether the
    /// innermost prompt lists places, which no buffer's row is.
    pub(super) fn fit_place(&mut self) -> bool {
        if !self.lists_places() {
            return false;
        }
        let Some(prompt) = self.prompt().map(crate::minibuffer::Prompt::id) else {
            return false;
        };
        let wanted = if self.reads_line() {
            self.typed_line_place()
        } else {
            (self.selected_place()).or_else(|| self.selected_line_place())
        };
        let wanted = wanted
            .filter(|_| !self.over_reading_float())
            .filter(|(id, _)| self.safe_behind(*id));
        let Some((id, at)) = wanted else {
            let kept = self.search_pending() && self.place_stand_in().is_some();
            if !kept {
                self.behind.stand_in = None;
            }
            return true;
        };
        if self.place_stand_in() == Some((id, at)) {
            return true;
        }
        let index = self.tree_index();
        self.behind.stand_in = self.make_place_stand_in(prompt, index, (id, at));
        true
    }

    /// The buffer and the place the stand-in shows, while it shows a place and still stands.
    pub(super) fn place_stand_in(&self) -> Option<(BufferId, usize)> {
        let at = self.standing()?.at?;
        let (window, _, _) = self.stand_in()?;
        Some((window.buffer(), at))
    }

    /// A stand-in for the window at `index` that shows `id` at `at`: from the window's own view
    /// while it shows the place, else with the place's line halfway down.
    pub(super) fn make_place_stand_in(
        &self,
        prompt: PromptId,
        index: usize,
        (id, at): (BufferId, usize),
    ) -> Option<StandIn> {
        let real = &self.windows[index];
        let under = *self.regions(real.id())?;
        let mut window = Window::new(real.id(), id);
        let shown = self.buffer(id)?;
        let regions = if self.reads_line() {
            // Line numbers while it reads, as `consult-goto-line-numbers` turns them on.
            let room = FrameSize {
                rows: self.frame.size().rows,
                columns: under.area().columns,
            };
            let gutter = frame::fitting_gutter(room, self.numbered_gutter_columns(&window));
            regions_with(under, gutter)
        } else {
            self.regions_for(&window, under)
        };
        window.set_size(regions.text.view_size());
        let display = shown.drawn();
        let revision = shown.revision();
        wrap_as(&mut window, shown, &self.frame);
        let scroll = if real.buffer() == id {
            real.scroll()
        } else {
            Scroll { start: 0, left: 0 }
        };
        let mut selections = SelectionSet::new(at);
        crate::editor::follow::clip_selections(&mut selections, &display, &[], false, None);
        window.restore_positions(selections, scroll, &display);
        let rows = window.size().rows;
        window.realize(&display, at, rows);
        window.realize_view(&display);
        let (row, top) = (window.cursor_row(&display), window.top_row(&display));
        if row < top || row >= top.saturating_add(rows) {
            let middle = window::recenter_top(row, window.size(), Recenter::Middle);
            window.set_top(middle, &display);
        }
        crate::editor::view::follow_in(&mut window, (&display, self.row_heights()), None);
        while window.realize_view(&display) {
            crate::editor::view::follow_in(&mut window, (&display, self.row_heights()), None);
        }
        Some(StandIn {
            prompt,
            window,
            revision,
            regions,
            under,
            excerpt: false,
            at: Some(at),
            insertion: None,
        })
    }

    /// While the tiled window `id` shows a list's place behind its float (ADR 0233): the
    /// window, the buffer and the place.
    pub fn place_behind(&self) -> Option<(WindowId, BufferId, usize)> {
        let (id, at) = self.place_stand_in()?;
        let (window, _, _) = self.stand_in()?;
        Some((window.id(), id, at))
    }

    /// What the tiled window `id` draws behind its text while it shows a list's place behind
    /// the float, as `screen` shows it ([`Editor::drawn_screen_of`]): into `band`, the place's
    /// line, every row of it in view, in hl-line's face; into `matches`, the search's matches in
    /// view, the place's as the current one: `M-s l`'s, or a project search's as it was when
    /// `C-M-n` asked for the row, also in a file's lines read around it (ADR 0233). Both are
    /// left empty otherwise.
    pub fn place_cells(
        &self,
        id: WindowId,
        screen: &Screen,
        band: &mut Vec<CellRect>,
        matches: &mut MatchCells,
    ) {
        band.clear();
        if self.read_place_cells(id, screen, band, matches) {
            return;
        }
        let shown = self
            .place_behind()
            .filter(|(window, _, _)| *window == id)
            .and_then(|(_, buffer, at)| Some((self.stand_in()?, buffer, at)));
        let Some(((window, buffer, regions), id, at)) = shown else {
            no_matches(matches);
            return;
        };
        let display = buffer.drawn();
        let line = window.cursor_point(&display).row;
        band.extend(line_band(line, regions.text, screen));
        match self.keyed_query() {
            Some(query) => {
                let preview = Preview::Buffer {
                    id,
                    start: 0,
                    cursor: at,
                };
                let shown = (buffer.text(), display, at, buffer.revision());
                self.match_cells_in((regions.text, screen), preview, shown, query, matches);
            }
            None => self.line_matches_behind((regions.text, screen), (id, at), matches),
        }
    }

    /// As [`Editor::place_cells`], while the tiled window `id` draws a file's lines read around
    /// a row's place (ADR 0233, PR E): gives whether it does. A recent file's first lines have
    /// no place to mark.
    fn read_place_cells(
        &self,
        id: WindowId,
        screen: &Screen,
        band: &mut Vec<CellRect>,
        matches: &mut MatchCells,
    ) -> bool {
        let around = matches!(self.keyed_target(), Some(Target::Around { .. }));
        let Some((stand_in, excerpt)) =
            (self.excerpt_stand_in()).filter(|(stand_in, _)| around && stand_in.window.id() == id)
        else {
            return false;
        };
        let (display, (text, cursor)) = (excerpt.drawn(), excerpt.text());
        let region = stand_in.regions.text;
        band.extend(line_band(
            display.offset_to_display_point(cursor).row,
            region,
            screen,
        ));
        let Some(query) = self.keyed_query() else {
            no_matches(matches);
            return true;
        };
        let (revision, preview) = (
            stand_in.revision,
            Preview::Excerpt {
                revision: stand_in.revision,
                cursor,
            },
        );
        let shown = (text, display, cursor, revision);
        self.match_cells_in((region, screen), preview, shown, query, matches);
        true
    }
}

/// Clears `matches`: none are drawn.
fn no_matches(matches: &mut MatchCells) {
    matches.preview_key = None;
    matches.current.clear();
    matches.others.clear();
}

/// The line and the column `typed` names, as consult reads them: `12`, `12:` or `12:3`.
fn parse_line(typed: &str) -> Option<(usize, usize)> {
    let (line, column) = typed.split_once(':').unwrap_or((typed, ""));
    let number = |digits: &str| {
        (digits.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| digits.parse().unwrap_or(usize::MAX))
    };
    if line.is_empty() {
        return None;
    }
    Some((
        number(line)?,
        if column.is_empty() {
            0
        } else {
            number(column)?
        },
    ))
}

/// Where `typed` goes in `text`, as [`Editor::typed_line_offset`] says.
fn line_offset(text: &Rope, typed: &str) -> Option<usize> {
    let (line, column) = parse_line(typed)?;
    let row = line.saturating_sub(1).min(text.line_count() - 1);
    let (start, end) = (text.line_start(row), text.line_end(row));
    // At most `column` characters: a line as long as the text costs no more than they.
    let mut at = start;
    let mut left = column;
    'line: for chunk in text.chunks_in_range(start..end) {
        for character in chunk.chars() {
            if left == 0 {
                break 'line;
            }
            left -= 1;
            at += character.len_utf8();
        }
    }
    Some(at)
}

#[cfg(test)]
mod tests;
