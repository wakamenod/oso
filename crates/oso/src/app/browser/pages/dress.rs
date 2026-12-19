//! What is drawn over each shown page's view (ADR 0313, sections 1 and 2, as amended): after
//! each frame, the frame's dress of each page (`draw::page_dresses`) is turned into the window
//! layer's overlay over its view, a dim of the theme's paper and a chip in its faces, drawn in
//! oso's own font (`chips`). The window layer is asked only for what changed.
//!
//! Must not depend on: how a frame is drawn, beyond its statuses and the pixels of a window's
//! text; CEF's own types.
//!
//! - A chip goes a cell from its page's top and side edges, a quarter of a row down, and is at
//!   most the page's width but those cells.
//! - The chips' font is loaded once for the window's scale, and again when the scale changes.
//! - A page's overlay is made only while the window has the focus, and kept from then on: a
//!   page opened while oso is in the background gets its dim and chip when oso is in front.
//! - Under `[ui] messages = "toast"`, a toast's chip, a panel with an edge, goes at the pixels of
//!   the cells its toast takes in the page's window, and the ask line's at its (ADR 0323).

use oso_platform::text::TextSystem;
use oso_platform::window::OverlayChip;
use oso_render::Face;

use super::super::super::App;
use super::super::super::draw::{Corner, PageAsk, PageDress, PageTell, page_dresses};
use chips::{Line, Picture, Run, paint, paint_line, paint_panel};

mod chips;

/// What a page's overlay was last asked to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app::browser) struct Dressed {
    /// The dim's colour and how far, or none.
    dim: Option<([u8; 3], f32)>,
    chip: Option<Chip>,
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
    scale: u64,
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
/// left, its rows of text in their colours, its fill and its edge's colour, at the window's
/// scale (its bits).
#[derive(Clone, Debug, PartialEq, Eq)]
struct TellChip {
    rect: [u32; 4],
    rows: Vec<Vec<(String, [u8; 3])>>,
    fill: [u8; 3],
    edge: [u8; 3],
    scale: u64,
}

/// A chip as asked for: where, its text in its colours on its fill, for a page `width` pixels
/// wide, at the window's scale (its bits).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Chip {
    corner: Corner,
    runs: Vec<(String, [u8; 3])>,
    fill: [u8; 3],
    width: u32,
    scale: u64,
}

/// What is drawn over the pages' views beyond each page's own: the last frame's dresses, kept
/// for their room, and the chips' font, once a chip was drawn.
#[derive(Default)]
pub(in crate::app::browser) struct Dress {
    dresses: Vec<PageDress>,
    font: Option<ChipFont>,
}

/// The chips' font, for the window's scale.
struct ChipFont {
    scale: f64,
    system: Box<dyn TextSystem>,
}

impl App {
    /// After each frame: each shown page's dim and chip, where they changed (ADR 0313).
    pub(in crate::app) fn dress_pages(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let scale = view.window.scale_factor();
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
            let (Some(child), Some(window), Some([_, _, width, _])) =
                (&page.view, page.window(), page.frame())
            else {
                continue;
            };
            let shown = dresses.iter().find(|dress| dress.window == window);
            let wanted = Dressed {
                dim: shown.filter(|dress| dress.dimmed).map(|_| (paper, dim)),
                chip: (shown.and_then(|dress| dress.chip.as_ref()))
                    .map(|chip| status_chip(chip, (fill, &ink), width, scale)),
                tell: (shown.and_then(|dress| dress.tell.as_ref()))
                    .map(|tell| tell_chip(tell, grid, (fill, &ink), scale)),
                ask: (shown.and_then(|dress| dress.ask.as_ref()))
                    .and_then(|ask| ask_chip(ask, grid, &theme, scale)),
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
            let font = dress.font.get_or_insert_with(|| ChipFont {
                scale,
                system: crate::text::load(scale),
            });
            if font.scale.to_bits() != scale.to_bits() {
                *font = ChipFont {
                    scale,
                    system: crate::text::load(scale),
                };
            }
            let pictures = pictures(&mut *font.system, &wanted);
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

/// The chip of `spans` in `corner`, on `fill`, its faces in `ink`'s colours, over a page `width`
/// pixels wide, at `scale`.
fn status_chip(
    (corner, spans): &(Corner, Vec<(String, Face)>),
    (fill, ink): ([u8; 3], &dyn Fn(Face) -> [u8; 3]),
    width: u32,
    scale: f64,
) -> Chip {
    Chip {
        corner: *corner,
        runs: (spans.iter())
            .map(|(text, face)| (text.clone(), ink(*face)))
            .collect(),
        fill,
        width,
        scale: scale.to_bits(),
    }
}

/// The toast's chip `tell` asks for, on `fill`, its faces in `ink`'s colours, its place by
/// `grid`, at `scale`.
fn tell_chip(
    tell: &PageTell,
    grid: oso_core::frame::PixelGrid,
    (fill, ink): ([u8; 3], &dyn Fn(Face) -> [u8; 3]),
    scale: f64,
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
        scale: scale.to_bits(),
    }
}

/// The pictures of `wanted`'s chips, by `system`, each with its top left over the page: the
/// status chip's, then the toast's, then the ask line's.
fn pictures(system: &mut dyn TextSystem, wanted: &Dressed) -> Vec<(u32, u32, Picture)> {
    let status = (wanted.chip.as_ref()).and_then(|chip| place(system, chip));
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
    let tell = tell.map(|(x, y, picture)| {
        let chip = status.as_ref().map(|(_, top, chip)| (*top, chip.height));
        (x, under(chip, y), picture)
    });
    let ask = (wanted.ask.as_ref()).and_then(|ask| {
        let [x, y, width, height] = ask.rect;
        paint_line(system, &ask.line, (ask.fill, ask.edge), (width, height))
            .map(|picture| (x, y, picture))
    });
    status.into_iter().chain(tell).chain(ask).collect()
}

/// Where a toast's chip asked for at `y` starts, under the status chip, its top and height in
/// `status`: a toast's cells start a row down, but the status chip ends a quarter row past that,
/// as it stands off the page's top (ADR 0323, section 1).
fn under(status: Option<(u32, u32)>, y: u32) -> u32 {
    status.map_or(y, |(top, height)| y.max(top + height))
}

/// The ask line's chip `ask` asks for, in `theme`'s colours, its place by `grid`, at `scale`.
fn ask_chip(
    ask: &PageAsk,
    grid: oso_core::frame::PixelGrid,
    theme: &oso_render::theme::Theme,
    scale: f64,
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
        scale: scale.to_bits(),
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

/// `chip`'s picture, by `system`, and where it goes over its page: its top left, in pixels from
/// the page's.
fn place(system: &mut dyn TextSystem, chip: &Chip) -> Option<(u32, u32, Picture)> {
    let Chip {
        corner,
        runs,
        fill,
        width,
        ..
    } = chip;
    let metrics = system.metrics();
    let inset_x = metrics.width.ceil().max(0.0) as u32;
    let inset_y = (metrics.height / 4.0).round().max(0.0) as u32;
    let runs: Vec<Run<'_>> = (runs.iter())
        .map(|(text, colour)| Run {
            text,
            colour: *colour,
        })
        .collect();
    let picture = paint(system, &runs, *fill, width.saturating_sub(2 * inset_x))?;
    let x = match corner {
        Corner::TopLeft => inset_x,
        Corner::TopRight => width.saturating_sub(inset_x + picture.width),
    };
    Some((x, inset_y, picture))
}
