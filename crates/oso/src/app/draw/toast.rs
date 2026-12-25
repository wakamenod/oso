//! A message as a toast under `[ui] messages = "toast"` (ADR 0301, B1): one small float at the
//! top right of its anchor, the tell's (ADR 0315), or at its bottom right while the primary
//! cursor's cell is under it, which shows what the echo line says, in the rows it needs.
//! Its text is 1.2 times as large as a buffer's, in a box with room around it (`place`).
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
use oso_core::frame::{CellRect, FloatFamily, PixelRect, cursor_rect};
use oso_core::motion::cursor_cells;
use oso_core::window::Screen;
use oso_render::{
    Bands, Face, FloatFill, Layer, Lift, MarkedLines, Pane, PaneContent, PaneId, PaneRows, Panel,
    Rules, Span,
};

use super::Cells;
use super::echo::{ABOUT, error_mark, words_face};
use crate::app::motion::Group;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub(in crate::app) use place::room;
use place::{Boxed, Place, Sizes};
use width::width_of;

pub(super) mod leaving;
mod place;
mod width;

/// The base of the toast's panes, a range of its own past the floats' edges'.
const TOAST_PANES: u32 = 1 << 27;
/// Those of a toast over a selected page (ADR 0323).
pub(super) const PAGE_TOAST_PANES: u32 = TOAST_PANES + 16;

/// The toast's panel, over every other float and their contents, the key list's too
/// (ADR 0301).
const PANEL: Layer = Layer(super::key_list::PANEL.0 + 6);

/// The panel's layer of a message's toast that fades, and of the keys tell's, its text's one
/// over it: under a toast that shows, and apart, as a panel is drawn in all of its anchor and
/// one layer holds no two that overlap.
const FADING: [Layer; 2] = [Layer(PANEL.0 - 4), Layer(PANEL.0 - 2)];

/// The fewest columns a toast takes where its anchor has them, as the tell's anchor makes room
/// for (ADR 0301).
const LEAST: usize = 30;

/// The most rows of the keys tell. A message's box is only where its anchor has as many, and a
/// taller one keeps off the cursor's whole row (ADR 0301, as amended).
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
    /// The cells its text takes, a column in from each side; those of `outer` in a box.
    inner: CellRect,
    /// Where its box and its text are in pixels, its text in the scaled font: a message's, where
    /// its anchor has the height; on the grid otherwise.
    boxed: Option<Boxed>,
    /// What it says: the message, its long paths short.
    text: String,
    /// Its rows, in bytes of `text`.
    rows: Vec<Range<usize>>,
    /// Whether the message goes on past its last row.
    cut: bool,
    /// Whether the message says something failed (ADR 0301, part A).
    error: bool,
    /// The mark before its text, an error's or none.
    mark: &'static str,
    /// The face of its text, [`words_face`]'s.
    words: Face,
    /// What the prefix key is for comes after its text (ADR 0301).
    about: bool,
    /// It is over a selected page, where a chip over the live page shows it (ADR 0323).
    on_page: bool,
    /// It is the keys tell, not a message.
    tell: bool,
}

/// The toast's spans, row by row.
pub(super) struct ToastSpans<'a> {
    toast: &'a Toast,
    rows: Vec<[Span<'a>; 3]>,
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
            let tell = Self::placed_at(anchor, (&status.echo, 0), cursor, Place::BottomLeft);
            return tell.map(|toast| Self {
                words: words_face(editor, status),
                ..toast
            });
        }
        let mark = if status.echo_error {
            error_mark(cells.looks.marks_as_text)
        } else {
            ""
        };
        let width = width_of(status);
        let text = (&status.echo[..], cells_of(mark), width);
        Self::placed(anchor, text, cursor, Sizes::of(editor)).map(|toast| Self {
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
        let mark = if error { error_mark(true) } else { "" };
        let width = width_of(status);
        let text = &status.echo[..];
        let toast = if message {
            Self::placed(
                anchor,
                (text, cells_of(mark), width),
                None,
                Sizes::of(editor),
            )?
        } else {
            Self::placed_at(anchor, (text, 0), None, Place::BottomLeft)?
        };
        Some(Self {
            error,
            mark,
            words: words_face(editor, status),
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
    /// Its box and its text's place, if it is in one.
    pub(in crate::app) fn boxed(&self) -> Option<Boxed> {
        self.boxed
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// Whether it says something failed.
    pub(in crate::app) fn error(&self) -> bool {
        self.error
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// Whether it is the keys tell's.
    pub(in crate::app) fn tell(&self) -> bool {
        self.tell
    }

    /// The keys tell with `about`, [`echo::about`](super::echo::about)'s, after its keys, on
    /// their row and whole, past half its anchor if need be, a column in from each side; without
    /// it where that has no room, and any other toast as it is (ADR 0301).
    pub(super) fn with_about(self, about: &str) -> Self {
        let columns = self.inner.columns + cells_of(about);
        if about.is_empty() || !self.tell || self.rows.len() != 1 || self.cut {
            return self;
        }
        // A column of padding and one of the anchor at each side.
        if columns + 4 > self.anchor.columns {
            return self;
        }
        Self {
            outer: CellRect {
                columns: columns + 2,
                ..self.outer
            },
            inner: CellRect {
                columns,
                ..self.inner
            },
            about: true,
            ..self
        }
    }

    /// Its spans: the mark, the row's text, and after it `about`, if it takes it, or on the last
    /// row of a message cut short, `…`.
    pub(in crate::app) fn spans<'a>(&'a self, about: &'a str) -> ToastSpans<'a> {
        let (mark, words) = (self.mark, self.words);
        let last = self.rows.len().saturating_sub(1);
        let span = |text, face| Span { text, face };
        let row = |(index, row): (usize, &Range<usize>)| {
            let after = if self.about {
                span(about, ABOUT)
            } else {
                span(if self.cut && index == last { CUT } else { "" }, words)
            };
            [
                span(if index == 0 { mark } else { "" }, Face::EchoError),
                span(self.text.get(row.clone()).unwrap_or_default(), words),
                after,
            ]
        };
        ToastSpans {
            rows: self.rows.iter().enumerate().map(row).collect(),
            toast: self,
        }
    }
}

impl ToastSpans<'_> {
    /// The clock of its motion (ADR 0299): none under a chip over a page, which shows it.
    pub(super) fn group(&self) -> Option<Group> {
        let group = if self.toast.tell {
            Group::Tell
        } else {
            Group::Toast
        };
        (!self.toast.on_page).then_some(group)
    }

    /// The cells its panel covers.
    pub(super) fn outer(&self) -> CellRect {
        self.toast.outer
    }

    /// Its lines, one per row it shows.
    pub(super) fn lines(&self) -> Vec<&[Span<'_>]> {
        self.rows.iter().map(|row| &row[..]).collect()
    }

    #[cfg(any(
        test,
        all(feature = "browser", target_os = "macos", target_arch = "aarch64")
    ))]
    /// Its rows as a chip over a page draws them: each row's text in its faces, the empty
    /// spans left out (ADR 0323).
    pub(in crate::app) fn chip_rows(&self) -> Vec<Vec<(String, Face)>> {
        (self.rows.iter())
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
    (spans, lines): (Option<&'a ToastSpans<'a>>, Option<&'a Vec<&'a [Span<'a>]>>),
    marks_as_text: bool,
    list: &mut Vec<Pane<'a>>,
) {
    let (Some(spans), Some(lines)) = (spans, lines) else {
        return;
    };
    let ids = if spans.toast.on_page {
        PAGE_TOAST_PANES
    } else {
        TOAST_PANES
    };
    push(((PaneId(ids), PANEL), spans, lines), marks_as_text, list);
}

/// Adds the two panes of a toast to `list`, `id` the first's.
fn push<'a>(
    ((id, layer), spans, lines): ((PaneId, Layer), &'a ToastSpans<'a>, &'a [&'a [Span<'a>]]),
    marks_as_text: bool,
    list: &mut Vec<Pane<'a>>,
) {
    let toast = spans.toast;
    list.push(Pane {
        id,
        region: toast.anchor,
        layer,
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
        rows: rows_of(toast, |boxed| boxed.panel),
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    });
    list.push(Pane {
        id: PaneId(id.0 + 1),
        region: toast.inner,
        layer: Layer(layer.0 + 1),
        origin: None,
        background: None,
        panel: None,
        bands: Bands {
            above: toast.boxed.is_some(),
            below: toast.boxed.is_some(),
        },
        rules: Rules::NONE,
        rows: rows_of(toast, |boxed| boxed.text),
        content: PaneContent::MarkedLines(MarkedLines {
            lines,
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

/// Where a pane of `toast` is: in the part of its box that `part` gives, if it is in one.
fn rows_of(toast: &Toast, part: impl Fn(Boxed) -> [u32; 4]) -> PaneRows<'static> {
    toast.boxed.map_or(PaneRows::Grid, |boxed| {
        let [x, y, width, height] = part(boxed).map(|px| px as f32);
        PaneRows::Boxed(PixelRect {
            x,
            y,
            width,
            height,
        })
    })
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

/// The cells `text` takes.
fn cells_of(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

#[cfg(test)]
mod tests;
