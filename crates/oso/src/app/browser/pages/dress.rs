//! What is drawn over each shown page's view (ADR 0313, ADR 0323): after each frame, the frame's
//! dress of each page (`draw::page_dresses`) is turned into the window layer's overlay over its
//! view, a dim of the theme's paper and chips in its faces, drawn in oso's own font (`chips`). The window layer is asked only for what changed.
//!
//! Must not depend on: how a frame is drawn, beyond its statuses and the pixels of a window's
//! text; CEF's own types.
//!
//! - The chips' font is the window's, at its size, line height and scale (ADR 0324): loaded once,
//!   and again when one of them changes.
//! - A page's overlay is made only while the window has the focus, and kept from then on: a
//!   page opened while oso is in the background gets its dim and chips when oso is in front.
//! - Under `[ui] messages = "toast"`, a toast's chip, a panel with an edge, goes at the pixels of
//!   the cells its toast takes in the page's window, and the ask line's at its (ADR 0323).

use oso_platform::text::TextSystem;
use oso_platform::window::OverlayChip;
use oso_render::Face;

use super::super::super::App;
use super::super::super::draw::{PageAsk, PageDress, PageTell, page_dresses};
use crate::text::Font;
use chips::{Line, Picture, Run, paint_line, paint_panel};

mod chips;

/// What a page's overlay was last asked to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app::browser) struct Dressed {
    /// The dim's colour and how far, or none.
    dim: Option<([u8; 3], f32)>,
    tell: Option<TellChip>,
    ask: Option<AskChip>,
}

/// The ask line's chip as asked for (ADR 0323, section 4): its place and size in pixels from
/// the page's top left, what is on it, its fill and its edge's colour, at the window's scale
/// (its bits).
#[derive(Clone, PartialEq, Eq)]
struct AskChip {
    rect: [u32; 4],
    line: Line,
    fill: [u8; 3],
    edge: [u8; 3],
    font: Font,
}

impl std::fmt::Debug for AskChip {
    /// Leaves out what the person typed.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AskChip")
            .field("rect", &self.rect)
            .finish_non_exhaustive()
    }
}

/// A toast's chip as asked for (ADR 0323): its place and size in pixels from the page's top
/// left, its rows of text in their colours, its fill and its edge's colour, in the
/// window's font.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TellChip {
    rect: [u32; 4],
    rows: Vec<Vec<(String, [u8; 3])>>,
    fill: [u8; 3],
    edge: [u8; 3],
    font: Font,
}

/// What is drawn over the pages' views beyond each page's own: the last frame's dresses, kept
/// for their room, and the chips' font, once a chip was drawn.
#[derive(Default)]
pub(in crate::app::browser) struct Dress {
    dresses: Vec<PageDress>,
    font: Option<ChipFont>,
}

/// The chips' font, the window's.
struct ChipFont {
    font: Font,
    system: Box<dyn TextSystem>,
}

impl App {
    /// After each frame: each shown page's dim and chips, where they changed (ADR 0313).
    pub(in crate::app) fn dress_pages(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let font = view.font;
        let dim = self.configuration.inactive_dim();
        let focused = self.terminals.focused;
        let mut engine = self.browser.engine.borrow_mut();
        let super::super::Engine { pages, dress, .. } = &mut *engine;
        let mut dresses = std::mem::take(&mut dress.dresses);
        page_dresses(
            &self.editor,
            (&self.statuses, view.frame_cells()),
            dim,
            &mut dresses,
        );
        let Some(theme) = oso_render::theme::themes()
            .get(self.editor.drawn_theme())
            .copied()
        else {
            return;
        };
        let grid = view.render_state.pixel_grid();
        let paper = theme.face_srgb(Face::Text).1;
        let fill = theme.face_srgb(Face::Float).1;
        let ink = |face: Face| theme.face_srgb(face).0;
        for page in pages.iter_mut() {
            let (Some(child), Some(window), Some(_)) = (&page.view, page.window(), page.frame())
            else {
                continue;
            };
            let shown = dresses.iter().find(|dress| dress.window == window);
            let wanted = Dressed {
                dim: shown.filter(|dress| dress.dimmed).map(|_| (paper, dim)),
                tell: (shown.and_then(|dress| dress.tell.as_ref()))
                    .map(|tell| tell_chip(tell, grid, (fill, &ink), font)),
                ask: (shown.and_then(|dress| dress.ask.as_ref()))
                    .and_then(|ask| ask_chip(ask, grid, &theme, font)),
            };
            if page.dressed.as_ref() == Some(&wanted) {
                continue;
            }
            // A page's overlay is made only while the window has the focus: made while it had
            // not, a page that had not shown yet sometimes never showed. It is made at the
            // first frame after the focus comes back, and kept then.
            if page.dressed.is_none() && !focused {
                continue;
            }
            let (rgb, opacity) = wanted.dim.unwrap_or((paper, 0.0));
            child.set_dim(rgb, opacity);
            let loaded = dress.font.get_or_insert_with(|| ChipFont {
                font,
                system: crate::text::load(font),
            });
            if loaded.font != font {
                *loaded = ChipFont {
                    font,
                    system: crate::text::load(font),
                };
            }
            let pictures = pictures(&mut *loaded.system, &wanted);
            let chips: Vec<OverlayChip<'_>> = (pictures.iter())
                .map(|(x, y, picture)| OverlayChip {
                    x: *x,
                    y: *y,
                    width: picture.width,
                    height: picture.height,
                    radius: picture.radius,
                    rgba: &picture.rgba,
                })
                .collect();
            child.set_chips(&chips);
            page.dressed = Some(wanted);
        }
        dress.dresses = dresses;
    }
}

/// The toast's chip `tell` asks for, on `fill`, its faces in `ink`'s colours, its place by
/// `grid`, in `font`.
fn tell_chip(
    tell: &PageTell,
    grid: oso_core::frame::PixelGrid,
    (fill, ink): ([u8; 3], &dyn Fn(Face) -> [u8; 3]),
    font: Font,
) -> TellChip {
    let edge = if tell.error {
        Face::EchoError
    } else {
        Face::FloatEdge
    };
    TellChip {
        rect: pixels(grid, tell.cells),
        rows: (tell.rows.iter())
            .map(|row| row.iter().map(|(text, face)| (text.clone(), ink(*face))))
            .map(Iterator::collect)
            .collect(),
        fill,
        edge: ink(edge),
        font,
    }
}

/// The pictures of `wanted`'s chips, by `system`, each with its top left over the page: the
/// toast's, then the ask line's.
fn pictures(system: &mut dyn TextSystem, wanted: &Dressed) -> Vec<(u32, u32, Picture)> {
    let tell = (wanted.tell.as_ref()).and_then(|tell| {
        let [x, y, width, height] = tell.rect;
        let rows: Vec<Vec<Run<'_>>> = (tell.rows.iter())
            .map(|row| {
                (row.iter())
                    .map(|(text, colour)| Run {
                        text,
                        colour: *colour,
                    })
                    .collect()
            })
            .collect();
        paint_panel(system, &rows, (tell.fill, tell.edge), (width, height))
            .map(|picture| (x, y, picture))
    });
    let ask = (wanted.ask.as_ref()).and_then(|ask| {
        let [x, y, width, height] = ask.rect;
        paint_line(system, &ask.line, (ask.fill, ask.edge), (width, height))
            .map(|picture| (x, y, picture))
    });
    tell.into_iter().chain(ask).collect()
}

/// The ask line's chip `ask` asks for, in `theme`'s colours, its place by `grid`, in `font`.
fn ask_chip(
    ask: &PageAsk,
    grid: oso_core::frame::PixelGrid,
    theme: &oso_render::theme::Theme,
    font: Font,
) -> Option<AskChip> {
    let ink = |face: Face| theme.face_srgb(face).0;
    let (on, caret) = theme.face_srgb(Face::Cursor);
    let composed = ask.composed.clone();
    Some(AskChip {
        rect: pixels(grid, ask.cells?),
        line: Line {
            fills: (ask.fills.iter())
                .map(|(cells, face)| (cells.clone(), theme.face_srgb(*face).1))
                .collect(),
            texts: (ask.texts.iter())
                .map(|(column, text, face)| (*column, text.clone(), ink(*face)))
                .collect(),
            caret: ask.caret.clone().map(|cells| (cells, on, caret)),
            composed: composed.map(|cells| (cells, ink(Face::Preedit))),
        },
        fill: theme.face_srgb(Face::Float).1,
        edge: ink(Face::FloatEdge),
        font,
    })
}

/// Where a panel of `cells` goes over its page, in pixels from the page's top left, by `grid`,
/// the window's: its left, top, width and height.
fn pixels(grid: oso_core::frame::PixelGrid, cells: oso_core::frame::CellRect) -> [u32; 4] {
    let origin = grid.rect(oso_core::frame::CellRect {
        row: 0,
        column: 0,
        rows: 1,
        columns: 1,
    });
    let rect = grid.rect(cells);
    let whole = |pixels: f32| pixels.round().max(0.0) as u32;
    [
        whole(rect.x - origin.x),
        whole(rect.y - origin.y),
        whole(rect.width),
        whole(rect.height),
    ]
}
