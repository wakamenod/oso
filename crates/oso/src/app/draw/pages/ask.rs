//! A one-row ask, or a search's line, on a selected page's ask line, as a chip over the live page shows it (ADR
//! 0323, section 4): what the panes the frame draws of it under the page's view show, cell by
//! cell, so that the window and a capture say the same.
//!
//! Must not depend on: the browser or the window layer; key presses or commands.
//!
//! - A passphrase shows the stars its pane does, and nothing of it reaches the chip.
//! - What it holds is what the person typed, so its `Debug` leaves the text out.

use std::fmt;
use std::ops::{ControlFlow, Range};

use oso_core::display_map::{DisplayPoint, Preedit, row_clusters, text_clusters};
use oso_core::editor::{Editor, Status};
use oso_core::frame::CellRect;
use oso_core::window::Screen;
use oso_render::{Face, Pane, PaneContent, Span, TextView};

use super::super::Cells;
use super::super::echo;
use super::super::edges::Edges;
use super::super::float::{self, Parts, Screens};
use super::super::replace_keys::ReplaceKeys;
use super::super::toast::{ask_line, takes_ask_line};

/// The ask line over a page: its cells are its columns from its panel's left edge.
#[derive(Clone, Default, PartialEq, Eq)]
pub(in crate::app) struct PageAsk {
    /// The cells its panel takes, from the top left of the page's text.
    pub(in crate::app) cells: Option<CellRect>,
    /// What is filled behind its text, in each face's background: a question's keys, a region.
    pub(in crate::app) fills: Vec<(Range<usize>, Face)>,
    /// Its text, each piece from the column it starts at.
    pub(in crate::app) texts: Vec<(usize, String, Face)>,
    /// The cells of its cursor's box.
    pub(in crate::app) caret: Option<Range<usize>>,
    /// The cells of a composition, and of the segment being converted in it.
    pub(in crate::app) composed: Option<(Range<usize>, Option<Range<usize>>)>,
}

impl fmt::Debug for PageAsk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PageAsk")
            .field("cells", &self.cells)
            .finish_non_exhaustive()
    }
}

/// The innermost prompt, or else a search, as its ask line's chip shows it, while it reads
/// there and no toast takes the line, with the keys `cells` names for a prompt and what `status`,
/// the selected window's, says of a search.
pub(super) fn page_ask(editor: &Editor, status: &Status, cells: &Cells) -> Option<PageAsk> {
    let line = ask_line(editor).filter(|_| !takes_ask_line(editor, status))?;
    if !editor.prompt_on_ask_line() {
        let spans = echo::spans(status, (Face::Text, ""), true, true);
        let lines = echo::lines(&spans);
        let mut panes = Vec::new();
        echo::panes((editor, status), &lines, true, &mut panes);
        let keys = ReplaceKeys::of(editor, status, &cells.edge_keys);
        let key_lines = keys.as_ref().map(ReplaceKeys::lines);
        if let (Some(keys), Some(lines)) = (&keys, &key_lines) {
            keys.pane(lines, &mut panes);
        }
        return Some(PageAsk::of(editor, line, &panes));
    }
    let mut answer = Screen::default();
    editor.prompt_screen(&mut answer);
    let parts = Parts::of(editor, &answer)?;
    let spans = parts.spans(true);
    let lines = spans.lines();
    let edges = Edges::of(editor, (&cells.edge_keys, &cells.beneath.asked), false);
    let edge_lines = edges.as_ref().map(Edges::lines);
    let screens = Screens {
        answer: &answer,
        preview: &Screen::default(),
        preview_fills: &[],
    };
    let mut panes = Vec::new();
    let frame = Edges::frame(edges.as_ref(), true);
    float::panes(editor, (&parts, screens, frame), &lines, &mut panes);
    if let (Some(edges), Some(lines)) = (&edges, &edge_lines) {
        edges.panes(lines, &mut panes);
    }
    Some(PageAsk::of(editor, line, &panes))
}

impl PageAsk {
    /// What `panes` show on `line`, the ask line's cells, and in its panel around them.
    fn of(editor: &Editor, line: CellRect, panes: &[Pane<'_>]) -> Self {
        let panel = float::ask_panel(line);
        let text = editor.tiled_regions().text;
        let mut ask = Self {
            cells: Some(CellRect {
                row: panel.row - text.row,
                column: panel.column - text.column,
                ..panel
            }),
            ..Self::default()
        };
        for pane in panes.iter().filter(|pane| pane.region.row == line.row) {
            ask.take(pane, panel.column);
        }
        ask
    }

    /// Adds what `pane` shows, on a panel that starts at column `left` of the frame.
    fn take(&mut self, pane: &Pane<'_>, left: usize) {
        let at = pane.region.column - left;
        if let Some(panel) = &pane.panel {
            let keys = panel.keys.iter().filter(|(cells, _)| cells.columns > 0);
            self.fills
                .extend(keys.map(|(cells, face)| (columns_of(cells, left), *face)));
            return;
        }
        let end = at + pane.region.columns;
        match &pane.content {
            PaneContent::Lines(rows) => self.spans(rows.first().copied(), at, end),
            PaneContent::MarkedLines(rows) => self.spans(rows.lines.first().copied(), at, end),
            PaneContent::Grid(view) => self.composing(view.preedit, at, end),
            PaneContent::Masked(masked) => {
                let stars = Span {
                    text: masked.text,
                    face: Face::Text,
                };
                self.spans(Some(&[stars]), at, end);
                let caret = at + masked.cursor;
                self.caret = (caret < end).then_some(caret..caret + 1);
            }
            PaneContent::Text(view) => self.answer(view, at..end, left),
            _ => {}
        }
    }

    /// Adds `spans` from column `at`, what would pass `end` left out.
    fn spans(&mut self, spans: Option<&[Span<'_>]>, at: usize, end: usize) {
        let mut column = at;
        for span in spans.unwrap_or_default() {
            for cluster in text_clusters(span.text, column) {
                column = cluster.column + cluster.cells;
                cluster.for_each_run(|run| {
                    self.push(run.column..run.column + run.cells, run.text, span.face, end);
                });
            }
        }
    }

    /// Adds what an input method composes in a search, from column `at`.
    fn composing(&mut self, preedit: Option<&Preedit>, at: usize, end: usize) {
        let Some(preedit) = preedit else {
            return;
        };
        let composed = Span {
            text: preedit.text(),
            face: Face::Preedit,
        };
        self.spans(Some(&[composed]), at, end);
        let place = |cells: Range<usize>| {
            let cells = cells.start.min(end)..cells.end.min(end);
            (!cells.is_empty()).then_some(cells)
        };
        let caret = preedit.caret();
        self.caret = caret.and_then(|(from, cells)| place(at + from..at + from + cells.max(1)));
        let (all, segment) = preedit.underlines(at);
        self.composed = place(all).map(|all| (all, segment.and_then(place)));
    }

    /// Adds the answer `view` shows in the cells `shown`: its row as it is scrolled, with what
    /// an input method composes in it, its region and its cursor's box.
    fn answer(&mut self, view: &TextView<'_>, shown: Range<usize>, left: usize) {
        let Some(row) = view.screen.rows().first() else {
            return;
        };
        for (face, cells) in view.fills {
            let cells = cells.iter().map(|cells| (columns_of(cells, left), *face));
            self.fills.extend(cells);
        }
        let origin = view.screen.origin(row);
        // A column of the row as one of the panel, where it shows.
        let place = |columns: Range<usize>| {
            let start = columns.start.max(origin) - origin + shown.start;
            let end = (columns.end.saturating_sub(origin) + shown.start).min(shown.end);
            (start < end).then_some(start..end)
        };
        let spliced = view.screen.preedit().map(|(at, _)| at.column);
        let preedit = spliced.zip(view.preedit);
        let mut cursor = preedit.map_or(view.cursor.column, |(at, preedit)| {
            at + preedit.caret().map_or(preedit.cells(), |(caret, _)| caret)
        });
        cursor = cursor.max(origin);
        let mut caret = cursor..cursor + 1;
        let from = DisplayPoint::new(row.line, origin);
        row_clusters(&view.display, from, preedit, false, |cluster, own| {
            if cluster.column >= origin + shown.len() {
                return ControlFlow::Break(());
            }
            if cluster.column == cursor {
                caret = cursor..cursor + cluster.cells.max(1);
            }
            let face = if own { Face::Preedit } else { Face::Text };
            cluster.for_each_run(|run| {
                // A wide character the answer's left edge cuts is not drawn.
                if run.column >= origin
                    && let Some(cells) = place(run.column..run.column + run.cells)
                {
                    self.push(
                        cells.start..cells.start + run.cells,
                        run.text,
                        face,
                        shown.end,
                    );
                }
            });
            ControlFlow::Continue(())
        });
        self.caret = place(caret);
        self.composed = preedit.and_then(|(at, preedit)| {
            let (all, segment) = preedit.underlines(at);
            Some((place(all)?, segment.and_then(place)))
        });
    }

    /// Adds `text` in `cells`, joined to the piece before it where both are of one face and of
    /// ASCII, whose cells any font of the grid keeps; another character keeps a column of its
    /// own, so that a font it falls back to moves nothing after it.
    fn push(&mut self, cells: Range<usize>, text: &str, face: Face, end: usize) {
        if cells.end > end || text.is_empty() {
            return;
        }
        if let Some((at, last, faced)) = self.texts.last_mut()
            && *faced == face
            && *at + last.len() == cells.start
            && last.is_ascii()
            && text.is_ascii()
        {
            last.push_str(text);
            return;
        }
        self.texts.push((cells.start, text.to_owned(), face));
    }
}

/// The columns of `cells` from column `left` of the frame.
fn columns_of(cells: &CellRect, left: usize) -> Range<usize> {
    let start = cells.column.saturating_sub(left);
    start..start + cells.columns
}
