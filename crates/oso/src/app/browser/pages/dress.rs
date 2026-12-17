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

use oso_platform::text::TextSystem;
use oso_platform::window::OverlayChip;
use oso_render::Face;

use super::super::super::App;
use super::super::super::draw::{Corner, PageDress, page_dresses};
use chips::{Picture, Run, paint};

mod chips;

/// What a page's overlay was last asked to show.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app::browser) struct Dressed {
    /// The dim's colour and how far, or none.
    dim: Option<([u8; 3], f32)>,
    chip: Option<Chip>,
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
        page_dresses(&self.editor, &self.statuses, dim, &mut dresses);
        let Some(theme) = oso_render::theme::themes()
            .get(self.editor.drawn_theme())
            .copied()
        else {
            return;
        };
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
                chip: shown
                    .and_then(|dress| dress.chip.as_ref())
                    .map(|(corner, spans)| {
                        let runs = (spans.iter())
                            .map(|(text, face)| (text.clone(), ink(*face)))
                            .collect();
                        Chip {
                            corner: *corner,
                            runs,
                            fill,
                            width,
                            scale: scale.to_bits(),
                        }
                    }),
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
            match wanted
                .chip
                .as_ref()
                .and_then(|chip| place(&mut *font.system, chip))
            {
                Some((x, y, picture)) => child.set_chips(&[OverlayChip {
                    x,
                    y,
                    width: picture.width,
                    height: picture.height,
                    radius: picture.radius,
                    rgba: &picture.rgba,
                }]),
                None => child.set_chips(&[]),
            }
            page.dressed = Some(wanted);
        }
        dress.dresses = dresses;
    }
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
