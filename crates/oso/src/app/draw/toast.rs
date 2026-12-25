//! A message as a toast under `[ui] messages = "toast"` (ADR 0301, B1): one small float at the
//! top right of its anchor, the tell's (ADR 0315), or at its bottom right while the primary
//! cursor's cell is under it, which shows what the echo line says, wrapped to two rows.
//! An error's edge and mark are in the error face. Keys in progress and an undo's progress show
//! the same way in the keys tell (ADR 0301, B2): at the anchor's bottom left, just above the key
//! list while it shows, or at its top left while the cursor's row is one of its rows. A jump's
//! line shows where a message does, away from the line labels at the left. The frame has no echo
//! row then, so a message its anchor's rows do not hold is cut to those it has, with `…`.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.

use std::ops::Range;

use oso_core::display_map::text_clusters;
use oso_core::editor::{Editor, Status};
use oso_core::frame::{CellRect, FloatFamily, cursor_rect};
use oso_core::motion::cursor_cells;
use oso_core::window::Screen;
use oso_render::{
    Bands, Face, FloatFill, Layer, Lift, MarkedLines, Pane, PaneContent, PaneId, PaneRows, Panel,
    Rules, Span,
};

use super::Cells;
use super::echo::error_mark;
use width::{Width, width_of};

mod width;

/// The base of the toast's panes, a range of its own past the floats' edges'.
const TOAST_PANES: u32 = 1 << 27;
/// Those of a toast over a selected page (ADR 0323).
pub(super) const PAGE_TOAST_PANES: u32 = TOAST_PANES + 16;

/// The toast's panel, over every other float and their contents, the key list's too
/// (ADR 0301).
const PANEL: Layer = Layer(super::key_list::PANEL.0 + 2);
/// Its text, over its panel.
const TEXT: Layer = Layer(PANEL.0 + 1);

/// The fewest columns a toast takes where its anchor has them, as the tell's anchor makes room
/// for (ADR 0301).
const LEAST: usize = 30;

/// The most rows a toast's text takes; the rest is cut with `…`, and the whole is in
/// `*Messages*` (ADR 0301).
const ROWS: usize = 2;

/// What marks a toast's text as cut.
const CUT: &str = "…";

/// The span of [`ToastSpans`] that holds an error's mark: its row and its index.
const ERROR_MARK_AT: &[(usize, usize)] = &[(0, 0)];

/// A toast to draw: where it goes and its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Toast {
    /// The anchor its panel and shadow are cut to.
    anchor: CellRect,
    /// The cells its panel covers.
    outer: CellRect,
    /// The cells its text takes, a column in from each side.
    inner: CellRect,
    /// Its rows of the message, in bytes of it.
    rows: [Range<usize>; ROWS],
    /// How many of `rows` it has.
    count: usize,
    /// Whether the message goes on past its last row.
    cut: bool,
    /// Whether the message says something failed (ADR 0301, part A).
    error: bool,
    /// The mark before its text, an error's or none.
    mark: &'static str,
    /// It is over a selected page, where a chip over the live page shows it (ADR 0323).
    on_page: bool,
}

/// Where in its anchor a toast goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// A message's: the top right, or the bottom right while the cursor is under it.
    TopRight,
    /// The keys tell's: the bottom left, or the top left while the cursor's row is one of its
    /// rows, as a cursor at a line's start is left of its panel.
    BottomLeft,
}

/// The toast's spans, row by row.
pub(super) struct ToastSpans<'a> {
    toast: Toast,
    rows: [[Span<'a>; 3]; ROWS],
}

impl Toast {
    /// The toast `status`'s echo line shows as, if one does: under `[ui] messages = "toast"`,
    /// `toasts`, while the echo line is a message or a jump's line, or keys in progress or an
    /// undo's progress in the keys tell, unless the selected window shows a page, which a float
    /// would freeze, where a chip over it does (ADR 0323).
    /// `cells` give the frame's looks, and the rows of the selected tiled window and the buffer
    /// float, for where the cursor is; the keys tell gives way to the key list after a prefix
    /// while that is `listed`, as its title row says the keys (ADR 0117).
    pub(super) fn of(
        editor: &Editor,
        status: &Status,
        cells: &Cells,
        listed: bool,
    ) -> Option<Self> {
        let message = status.echo_is_message();
        let tell = status.echo_is_tell() && !listed;
        if !cells.looks.toasts || !(message || tell) {
            return None;
        }
        if over_page(editor) {
            return Self::on_page(editor, status);
        }
        // A done word shows in the header, or nowhere once its while is over (ADR 0301, as
        // amended).
        let besides = (cells.edge_keys.help(), cells.update.as_ref());
        let looks = cells.looks;
        if status.echo_is_done()
            && (looks.done_over || super::tiled::says_done(editor, status, besides, looks))
        {
            return None;
        }
        let anchor = beside_card(editor.float_anchor(FloatFamily::Tell), editor.search_card());
        let tiled = super::tiled::selected_screen(editor, &cells.windows);
        let cursor = cursor_cell(editor, (tiled, &cells.beneath.buffer_float));
        if !message {
            return Self::placed_at(anchor, (&status.echo, 0), cursor, Place::BottomLeft);
        }
        let mark = if status.echo_error {
            error_mark(cells.looks.marks_as_text)
        } else {
            ""
        };
        let width = width_of(status);
        Self::placed(anchor, (&status.echo, cells_of(mark), width), cursor).map(|toast| Self {
            error: status.echo_error,
            mark,
            ..toast
        })
    }

    /// The toast over the selected page, under toasts, while the echo line is a message or a
    /// tell (ADR 0323): in the page's text, a message at the top right and a tell at the
    /// bottom left. A chip over the live page shows it, so the frame draws it under the page's
    /// view, where only a capture sees it. Its error's mark is text, as a chip draws no image
    /// (D2). Above the ask line while a prompt or a search reads there, or in its place until
    /// the next key on a page with no row between.
    pub(in crate::app) fn on_page(editor: &Editor, status: &Status) -> Option<Self> {
        let message = status.echo_is_message();
        if !editor.toasts() || !(message || status.echo_is_tell()) || !over_page(editor) {
            return None;
        }
        let text = editor.tiled_regions().text;
        let ask = usize::from(ask_line(editor).is_some());
        let anchor = CellRect {
            rows: text.rows.saturating_sub(ask).max(text.rows.min(1)),
            ..text
        };
        let error = message && status.echo_error;
        let (mark, place, width) = match (message, error) {
            (true, true) => (error_mark(true), Place::TopRight, Width::Half),
            (true, false) => ("", Place::TopRight, width_of(status)),
            (false, _) => ("", Place::BottomLeft, Width::Half),
        };
        let text = (&status.echo[..], cells_of(mark), width);
        let toast = Self::placed_in(anchor, text, None, place)?;
        Some(Self {
            error,
            mark,
            on_page: true,
            ..toast
        })
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// The cells its panel covers.
    pub(in crate::app) fn outer(&self) -> CellRect {
        self.outer
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// Whether it says something failed.
    pub(in crate::app) fn error(&self) -> bool {
        self.error
    }

    /// The toast of `text`, after a mark of `taken` cells, in `anchor`: as wide as it needs, at
    /// most what `width` lets it take or [`LEAST`], whichever is more, at its top right, or its
    /// bottom right where `cursor` is under that. `None` where the anchor has no room.
    fn placed(
        anchor: CellRect,
        text: (&str, usize, Width),
        cursor: Option<CellRect>,
    ) -> Option<Self> {
        Self::placed_in(anchor, text, cursor, Place::TopRight)
    }

    /// As [`Self::placed`], at `place`, at most half the anchor's columns.
    fn placed_at(
        anchor: CellRect,
        (text, taken): (&str, usize),
        cursor: Option<CellRect>,
        place: Place,
    ) -> Option<Self> {
        Self::placed_in(anchor, (text, taken, Width::Half), cursor, place)
    }

    /// As [`Self::placed`], at `place`.
    fn placed_in(
        anchor: CellRect,
        (text, taken, width): (&str, usize, Width),
        cursor: Option<CellRect>,
        place: Place,
    ) -> Option<Self> {
        if room(anchor).0 <= taken {
            return None;
        }
        let (rows, count, cut, widest) = width::rows(text, taken, anchor, width);
        if count == 0 {
            return None;
        }
        let outer_columns = widest + 2;
        // On the frame's top row a panel hangs from the frame's edge, as a prompt's does
        // (ADR 0075); a toast floats a row lower, its edge whole, where the anchor has the rows.
        let below_edge = usize::from(anchor.row == 0 && anchor.rows > count);
        let top_row = anchor.row + below_edge;
        let bottom_row = anchor.row + anchor.rows - count;
        let (column, first, second) = match place {
            Place::TopRight => {
                let right = anchor.column + anchor.columns - 1;
                (right - outer_columns, top_row, bottom_row)
            }
            Place::BottomLeft => (anchor.column + 1, bottom_row, top_row),
        };
        let first = CellRect {
            row: first,
            column,
            rows: count,
            columns: outer_columns,
        };
        let under = |cursor: CellRect| match place {
            Place::TopRight => overlap(cursor, first),
            Place::BottomLeft => {
                cursor.row < first.row + first.rows && first.row < cursor.row + cursor.rows
            }
        };
        let outer = if cursor.is_some_and(under) {
            CellRect {
                row: second,
                ..first
            }
        } else {
            first
        };
        let inner = CellRect {
            column: outer.column + 1,
            columns: widest,
            ..outer
        };
        Some(Self {
            anchor,
            outer,
            inner,
            rows,
            count,
            cut,
            error: false,
            mark: "",
            on_page: false,
        })
    }

    /// Its spans for `text`, the message it was made of: the mark, the row's text, and on the
    /// last row of a message cut short, `…`.
    pub(in crate::app) fn spans(self, text: &str) -> ToastSpans<'_> {
        let mark = self.mark;
        let row = |index: usize| text.get(self.rows[index].clone()).unwrap_or_default();
        let tail = |index: usize| {
            if self.cut && index + 1 == self.count {
                CUT
            } else {
                ""
            }
        };
        let span = |text, face| Span { text, face };
        ToastSpans {
            rows: [
                [
                    span(mark, Face::EchoError),
                    span(row(0), Face::Text),
                    span(tail(0), Face::Text),
                ],
                [
                    span("", Face::Text),
                    span(row(1), Face::Text),
                    span(tail(1), Face::Text),
                ],
            ],
            toast: self,
        }
    }
}

impl<'a> ToastSpans<'a> {
    /// The cells its panel covers.
    pub(super) fn outer(&self) -> CellRect {
        self.toast.outer
    }

    /// Its lines, one per row it shows.
    pub(super) fn lines(&'a self) -> [&'a [Span<'a>]; ROWS] {
        self.rows.each_ref().map(|row| &row[..])
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// Its rows as a chip over a page draws them: each row's text in its faces, the empty
    /// spans left out (ADR 0323).
    pub(in crate::app) fn chip_rows(&self) -> Vec<Vec<(String, Face)>> {
        (self.rows.iter().take(self.toast.count))
            .map(|row| {
                (row.iter().filter(|span| !span.text.is_empty()))
                    .map(|span| (span.text.to_owned(), span.face))
                    .collect()
            })
            .collect()
    }
}

/// Where the frame's cell `(0, 0)` is on the grid a toast is drawn on under cards: its
/// anchor's, the page's over a selected page, so that the frame's is under its chip.
pub(super) fn origin(editor: &Editor) -> [u32; 2] {
    if over_page(editor) {
        let text = editor.tiled_regions().text;
        return editor.frame().origin_at(text.row, text.column);
    }
    editor.float_origin(FloatFamily::Tell)
}

/// Whether a pane is a toast's over a selected page, which a chip over the live page shows:
/// it does not cover the page, which stays live (ADR 0323).
pub(super) fn under_a_chip(id: PaneId) -> bool {
    (PAGE_TOAST_PANES..PAGE_TOAST_PANES + 2).contains(&id.0)
}

/// The toast's panes into `list`, if one shows: its panel, cut to its anchor, and `lines`, its
/// rows, over every other float (ADR 0301). An error's mark is drawn as an image unless
/// `marks_as_text` (ADR 0231).
pub(super) fn panes<'a>(
    (spans, lines): (
        Option<&'a ToastSpans<'a>>,
        Option<&'a [&'a [Span<'a>]; ROWS]>,
    ),
    marks_as_text: bool,
    list: &mut Vec<Pane<'a>>,
) {
    let (Some(spans), Some(lines)) = (spans, lines) else {
        return;
    };
    let toast = &spans.toast;
    let ids = if toast.on_page {
        PAGE_TOAST_PANES
    } else {
        TOAST_PANES
    };
    list.push(Pane {
        id: PaneId(ids),
        region: toast.anchor,
        layer: PANEL,
        origin: None,
        background: None,
        panel: Some(Panel {
            cells: toast.outer,
            field: None,
            field_room: toast.outer,
            keys: &[],
            selected: None,
            marked: None,
            fill: FloatFill::Surface,
            edge: if toast.error {
                Face::EchoError
            } else {
                Face::FloatEdge
            },
            chips: &[],
            inside: oso_render::Inside::NONE,
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    });
    list.push(Pane {
        id: PaneId(ids + 1),
        region: toast.inner,
        layer: TEXT,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::MarkedLines(MarkedLines {
            lines: &lines[..toast.count],
            marks: if toast.error && !marks_as_text && !toast.on_page {
                ERROR_MARK_AT
            } else {
                &[]
            },
        }),
        dim: 0.0,
        lift: Lift::NONE,
    });
}

/// Whether the selected window shows a page and no buffer float holds the keys, where a toast
/// is a chip over the live page (ADR 0323), as a float would freeze it (ADR 0315, Q7).
fn over_page(editor: &Editor) -> bool {
    editor.buffer_float_layout().is_none() && editor.tiled().1.is_page()
}

/// The cells of the selected page's ask line, while a prompt or a search reads there.
pub(super) fn ask_line(editor: &Editor) -> Option<CellRect> {
    if editor.prompt_on_ask_line() {
        return editor.prompt_layout().map(|layout| layout.regions.outer);
    }
    editor.search_card().filter(|_| over_page(editor))
}

/// Whether a toast over the selected page takes the ask line until the next key, as the page has
/// no other row for it: a message says why an ask went on, so it comes first.
pub(super) fn takes_ask_line(editor: &Editor, status: &Status) -> bool {
    ask_line(editor).is_some_and(|line| {
        Toast::on_page(editor, status)
            .is_some_and(|toast| toast.outer.row + toast.outer.rows > line.row)
    })
}

/// The primary cursor's cells, in the buffer float that holds the keys, or else in the selected
/// tiled window: `screens` are their rows. `None` while it is out of view.
fn cursor_cell(editor: &Editor, (tiled, float): (Option<&Screen>, &Screen)) -> Option<CellRect> {
    let (text, screen) = match editor.buffer_float_layout() {
        Some(regions) => (regions.inner, float),
        None => (editor.tiled_regions().text, tiled?),
    };
    let (window, buffer) = editor.current();
    let display = buffer.display();
    let point = window.cursor_point(&display);
    cursor_rect(text, screen, point, cursor_cells(&display, point))
}

/// The part of `anchor` a toast is placed in while the search card shows on `card`'s row:
/// above a card at the bottom, so the keys tell sits on it, and below one at the top, so that a
/// message's toast covers none of it (ADR 0301, B2b).
fn beside_card(anchor: CellRect, card: Option<CellRect>) -> CellRect {
    let Some(card) = card.filter(|card| (anchor.row..anchor.row + anchor.rows).contains(&card.row))
    else {
        return anchor;
    };
    if card.row + 1 == anchor.row + anchor.rows {
        CellRect {
            rows: card.row - anchor.row,
            ..anchor
        }
    } else {
        CellRect {
            row: card.row + 1,
            rows: anchor.row + anchor.rows - card.row - 1,
            ..anchor
        }
    }
}

/// Whether two rectangles share a cell.
fn overlap(a: CellRect, b: CellRect) -> bool {
    a.row < b.row + b.rows
        && b.row < a.row + a.rows
        && a.column < b.column + b.columns
        && b.column < a.column + a.columns
}

/// The cells `text` takes.
fn cells_of(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

/// The cells of text a row of a toast in `anchor` has at most, and its rows.
pub(in crate::app) fn room(anchor: CellRect) -> (usize, usize) {
    // A column of the anchor at its right, so the toast stands off the edge.
    let most = (anchor.columns / 2)
        .max(LEAST)
        .min(anchor.columns.saturating_sub(1));
    (most.saturating_sub(2), anchor.rows.min(ROWS))
}

/// `text` in rows of at most `columns` cells, the first after `taken` cells, each ending after
/// its last space where a word would not fit, and at most `most`: their byte ranges, how many,
/// whether text is left out, and the widest row's cells, `taken` included. A last row that
/// leaves text out keeps a cell for `…`.
fn wrap(
    text: &str,
    (columns, most): (usize, usize),
    taken: usize,
) -> ([Range<usize>; ROWS], usize, bool, usize) {
    // A cluster: its bytes, its cells, and whether it is a space a row may end after.
    struct Piece {
        bytes: Range<usize>,
        cells: usize,
        space: bool,
    }
    // Only what two rows can hold is looked at, however long the message.
    let mut seen = 0;
    let room = most * columns;
    let pieces: Vec<Piece> = text_clusters(text, 0)
        .take_while(|cluster| {
            let fits = seen <= room;
            seen += cluster.cells;
            fits
        })
        .map(|cluster| Piece {
            bytes: cluster.offset..cluster.offset + cluster.text.len(),
            cells: cluster.cells,
            space: cluster.text == " ",
        })
        .collect();
    let looked = pieces.last().map_or(0, |piece| piece.bytes.end);
    let mut spans = [0..0, 0..0];
    let mut count = 0;
    let mut next = 0;
    while next < pieces.len() && count < most {
        let width = columns.saturating_sub(if count == 0 { taken } else { 0 });
        let (first, mut end, mut used, mut after_space) = (next, next, 0, None);
        while end < pieces.len() && used + pieces[end].cells <= width {
            used += pieces[end].cells;
            end += 1;
            if pieces[end - 1].space {
                after_space = Some(end);
            }
        }
        // A word that would not fit goes to the next row, where there is one.
        if end < pieces.len() && count + 1 < most {
            end = after_space.filter(|&at| at > first).unwrap_or(end);
        }
        // A cluster wider than the row goes in anyway, cut by the pane.
        end = end.max(first + 1);
        spans[count] = first..end;
        count += 1;
        next = end;
    }
    let cut = next < pieces.len() || looked < text.len();
    if cut && count > 0 {
        // Room for `…` on the last row.
        let last = &mut spans[count - 1];
        let width = columns.saturating_sub(if count == 1 { taken } else { 0 });
        let row_cells =
            |row: &Range<usize>| pieces[row.clone()].iter().map(|p| p.cells).sum::<usize>();
        while last.end > last.start + 1 && row_cells(&*last) + 1 > width {
            last.end -= 1;
        }
    }
    let bytes = |row: &Range<usize>| match (pieces.get(row.start), row.end.checked_sub(1)) {
        (Some(first), Some(last)) if row.end > row.start => {
            first.bytes.start..pieces[last].bytes.end
        }
        _ => 0..0,
    };
    let widths = spans
        .clone()
        .map(|row| pieces[row].iter().map(|p| p.cells).sum::<usize>());
    let widest = (0..count)
        .map(|index| {
            widths[index]
                + if index == 0 { taken } else { 0 }
                + usize::from(cut && index + 1 == count)
        })
        .max()
        .unwrap_or(0);
    (spans.clone().map(|row| bytes(&row)), count, cut, widest)
}

#[cfg(test)]
mod tests;
