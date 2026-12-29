//! What is drawn over each shown page's view (ADR 0313, ADR 0323): after each frame, the frame's
//! dress of the selected page (`draw::page_dress`) is turned into the window layer's overlay over
//! its view, chips in the theme's faces, drawn in oso's own font (`chips`). The window layer is asked only for what changed.
//!
//! Must not depend on: how a frame is drawn, beyond its statuses and the pixels of a window's
//! text; CEF's own types.
//!
//! - The chips' font is the window's, at its size, line height and scale (ADR 0324): loaded once,
//!   and again when one of them changes.
//! - A page's overlay is made the first time it has something to show while the window has the
//!   focus, and kept from then on.
//! - Under `[ui] messages = "toast"`, a toast's chip, a panel with an edge, goes at the pixels of
//!   the cells its toast takes in the page's window, and the ask line's at its (ADR 0323).
//! - A toast's chip comes and goes with a toast's motion (ADR 0299): it is lifted as the frame
//!   says, with the picture it has.

use oso_platform::text::{FontStyle, TextSystem};
use oso_platform::window::{ChildView, OverlayChip};
use oso_render::{Face, Lift};

use super::super::super::App;
use super::super::super::draw::{PageAsk, PageTell, page_dress};
use crate::text::Font;
use chips::{Line, Look, Picture, Run, paint_line, paint_panel};

mod chips;

/// What a page's overlay was last asked to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app::browser) struct Dressed {
    /// A message's chip, then the keys tell's.
    tells: [Option<TellChip>; 2],
    ask: Option<AskChip>,
    /// How each of `tells` is drawn (ADR 0299).
    lifts: [Lift; 2],
}

/// The index of the ask line's chip, after the toasts'.
const ASK: usize = 2;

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
    /// Where its text starts in it, if it is in a box of its own, in the scaled font.
    inside: Option<[u32; 2]>,
    rows: Vec<Vec<(String, [u8; 3], FontStyle)>>,
    fill: [u8; 3],
    edge: [u8; 3],
    font: Font,
}

/// What is drawn over the pages' views beyond each page's own: the chips' font, once a chip was
/// drawn.
#[derive(Default)]
pub(in crate::app::browser) struct Dress {
    font: Option<ChipFont>,
}

/// The chips' font, the window's.
struct ChipFont {
    font: Font,
    system: Box<dyn TextSystem>,
    /// A message's, the scaled font (ADR 0301, as amended).
    scaled: Box<dyn TextSystem>,
}

impl ChipFont {
    fn load(font: &Font) -> Self {
        let (system, scaled, _) = crate::text::load_both(font);
        Self {
            font: font.clone(),
            system,
            scaled,
        }
    }
}

impl App {
    /// After each frame: each shown page's chips, where they changed (ADR 0313).
    pub(in crate::app) fn dress_pages(&mut self) {
        let Some(view) = &self.view else {
            return;
        };
        let font = &view.font;
        let focused = self.terminals.focused;
        let mut engine = self.browser.engine.borrow_mut();
        let super::super::Engine { pages, dress, .. } = &mut *engine;
        let dressed = page_dress(&self.editor, (&self.statuses, view.frame_cells()));
        // The frame's own: `draw` gives the renderer the theme (`draw::theme::take`) before it builds
        // the frame, and dresses the pages after it, so a page follows a preview in the same frame
        // (ADR 0291, ADR 0376).
        let theme = view.render_state.theme();
        let grid = view.render_state.pixel_grid();
        let fill = theme.face_srgb(Face::Float).1;
        let ink = |face: Face| theme.face_srgb(face).0;
        for page in pages.iter_mut() {
            let (Some(child), Some(window), Some(_)) = (&page.view, page.window(), page.frame())
            else {
                continue;
            };
            let shown = dressed.as_ref().filter(|dress| dress.window == window);
            let (tell, lifts) = shown.map_or((None, [None; 2]), |dress| {
                (dress.tell.as_ref(), dress.lifts)
            });
            let last = page.dressed.take();
            let was = last.clone().unwrap_or_default();
            let chip = |keys: bool| {
                let own = tell.filter(|tell| tell.keys == keys);
                own.map(|tell| tell_chip(tell, grid, (fill, &ink), font.clone()))
                    // One that fades has its picture already.
                    .or_else(|| lifts[usize::from(keys)].and(was.tells[usize::from(keys)].clone()))
            };
            let wanted = Dressed {
                tells: [chip(false), chip(true)],
                ask: (shown.and_then(|dress| dress.ask.as_ref()))
                    .and_then(|ask| ask_chip(ask, grid, theme, font.clone())),
                lifts: lifts.map(|lift| lift.unwrap_or(Lift::NONE)),
            };
            // A page's overlay is made only while the window has the focus: made while it had
            // not, a page that had not shown yet sometimes never showed. It is made at the
            // first frame after the focus comes back, and kept then.
            if was == wanted || (last.is_none() && !focused) {
                page.dressed = last;
                continue;
            }
            if was.tells != wanted.tells || was.ask != wanted.ask {
                let fonts = dress.fonts(font);
                for index in 0..2 {
                    if was.tells[index] != wanted.tells[index] {
                        let tell = wanted.tells[index].as_ref();
                        let picture = tell.and_then(|tell| tell_picture(fonts, tell));
                        set_chip(child, index, picture.as_ref());
                    }
                }
                if was.ask != wanted.ask {
                    let ask = wanted.ask.as_ref();
                    let picture = ask.and_then(|ask| ask_picture(&mut *fonts.system, ask));
                    set_chip(child, ASK, picture.as_ref());
                }
            }
            for (index, lift) in wanted.lifts.iter().enumerate() {
                // A chip just set is in its place.
                let is = if was.tells[index] == wanted.tells[index] {
                    was.lifts[index]
                } else {
                    Lift::NONE
                };
                if is != *lift {
                    child.lift_chip(index, lift.opacity, lift.down);
                }
            }
            page.dressed = Some(wanted);
        }
    }
}

impl Dress {
    /// The text systems of `font`, the window's, loaded once.
    fn fonts(&mut self, font: &Font) -> &mut ChipFont {
        let loaded = self.font.get_or_insert_with(|| ChipFont::load(font));
        if loaded.font != *font {
            *loaded = ChipFont::load(font);
        }
        loaded
    }
}

/// Shows `picture` and its place as the chip of `child` at `index`, or nothing.
fn set_chip(child: &ChildView, index: usize, picture: Option<&(u32, u32, Picture)>) {
    let chip = picture.map(|(x, y, picture)| OverlayChip {
        x: *x,
        y: *y,
        width: picture.width,
        height: picture.height,
        radius: picture.radius,
        rgba: &picture.rgba,
    });
    child.set_chip(index, chip.as_ref());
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
        rect: (tell.boxed).map_or_else(|| pixels(grid, tell.cells), |[panel, _]| panel),
        inside: tell
            .boxed
            .map(|[panel, text]| [text[0] - panel[0], text[1] - panel[1]]),
        rows: (tell.rows.iter())
            .map(|row| {
                row.iter()
                    .map(|(text, face)| (text.clone(), ink(*face), style(*face)))
            })
            .map(Iterator::collect)
            .collect(),
        fill,
        edge: ink(edge),
        font,
    }
}

/// The picture of `tell`'s chip, by `fonts`, a message's in a box in the scaled one, with its top
/// left over the page.
fn tell_picture(fonts: &mut ChipFont, tell: &TellChip) -> Option<(u32, u32, Picture)> {
    let [x, y, width, height] = tell.rect;
    let rows: Vec<Vec<Run<'_>>> = (tell.rows.iter())
        .map(|row| {
            (row.iter())
                .map(|(text, colour, style)| Run {
                    text,
                    colour: *colour,
                    style: *style,
                })
                .collect()
        })
        .collect();
    let look = Look::on_cells(fonts.system.metrics());
    let (system, look) = match tell.inside {
        Some(inside) => (&mut *fonts.scaled, Look { inside, ..look }),
        None => (&mut *fonts.system, look),
    };
    paint_panel(system, &rows, (tell.fill, tell.edge), (width, height), look)
        .map(|picture| (x, y, picture))
}

/// The picture of `ask`'s chip, by `system`, with its top left over the page.
fn ask_picture(system: &mut dyn TextSystem, ask: &AskChip) -> Option<(u32, u32, Picture)> {
    let [x, y, width, height] = ask.rect;
    paint_line(system, &ask.line, (ask.fill, ask.edge), (width, height))
        .map(|picture| (x, y, picture))
}

/// The style of a chip's text in `face`: a key to press and keys in progress are bold (ADR 0354).
fn style(face: Face) -> FontStyle {
    match face {
        Face::Key | Face::MenuKey | Face::OrgStrong => FontStyle::Bold,
        _ => FontStyle::Regular,
    }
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
                .map(|(column, text, face)| (*column, text.clone(), ink(*face), style(*face)))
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
