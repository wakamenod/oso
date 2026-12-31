//! A jump's labels over a text pane (ADR 0116): the text's glyphs they hide, and their fills and
//! keys, drawn over everything else in the pane's layer, so a float still covers them.
//!
//! Must not depend on: `capture`, `paint` or a font backend.
//!
//! - The labels come sorted by row, then column. A row finds its own with a search, and its
//!   glyphs, which come in rising columns, walk them once.
//! - A label's keys are printable ASCII, one a cell, or the light shade, `░`, a review pane's
//!   filler rows are drawn in (ADR 0199). Each is shaped once, alone, and kept until the font
//!   changes, so a frame of labels shapes nothing. The marks of a cut row, `›` and `‹`, are kept
//!   so too (`cut`). Anything else in a label's text draws no glyph.
//! - What the labels draw is held back while their layer is built ([`Over`]), and goes in a
//!   layer of its own just in front of it, so no glyph of another row or pane paints over a
//!   label.

use std::ops::Range;

use oso_core::frame::{CellRect, PixelRect};
use oso_core::window::Screen;
use oso_platform::text::{FontStyle, ShapedGlyph, TextSystem};

use super::{Draws, GlyphSource, LayerDraw, cut};
use crate::grid::{Grapheme, PlacedGlyph, Placer};
use crate::pane::{Face, Pane, Span};
use crate::shape::Rect;
use crate::text::{GlyphInstance, Layout};

/// The characters a label's key may draw: printable ASCII but the space, which draws nothing.
const KEYS: Range<u8> = b'!'..b'\x7f';

/// How many [`KEYS`] there are.
const KEY_COUNT: usize = (KEYS.end - KEYS.start) as usize;

/// The light shade a review pane's filler rows are drawn in (ADR 0199), kept after [`KEYS`].
const SHADE: char = '\u{2591}';

/// The marks of a cut row, kept after [`SHADE`].
const CUT_MARKS: [char; 2] = [cut::ON, cut::BACK];

/// How many characters are kept: [`KEYS`], [`SHADE`] and [`CUT_MARKS`].
const DRAWN: usize = KEY_COUNT + 1 + CUT_MARKS.len();

/// The labels on one frame row, from the first that may still cover a glyph, the columns a
/// message's bar stands in (ADR 0327), and the cell a cut row's mark stands in (`cut`).
pub(super) struct Covered<'a>(&'a [(CellRect, Span<'a>)], Range<i64>, Range<i64>);

impl<'a> Covered<'a> {
    /// None: for text no label is drawn over.
    pub(super) const NONE: Covered<'static> = Covered(&[], 0..0, 0..0);

    /// The labels of `labels`, sorted by row, then column, that are on frame row `row`.
    pub(super) fn on(labels: &'a [(CellRect, Span<'a>)], row: i64) -> Self {
        let row_of = |cells: &CellRect| i64::try_from(cells.row).unwrap_or(i64::MAX);
        let start = labels.partition_point(|(cells, _)| row_of(cells) < row);
        let rest = &labels[start..];
        Self(
            &rest[..rest.partition_point(|(cells, _)| row_of(cells) <= row)],
            0..0,
            0..0,
        )
    }

    /// And the row's columns `bar`, which a message's bar stands in.
    pub(super) fn and(self, bar: Range<i64>) -> Self {
        Self(self.0, bar, self.2)
    }

    /// And the row's columns `cut`, which a cut row's mark stands in.
    pub(super) fn and_cut(self, cut: Range<i64>) -> Self {
        Self(self.0, self.1, cut)
    }

    /// Whether a label, a bar or a cut row's mark covers any of the frame's columns `columns` on
    /// the row. Asked in rising starts, as a row's glyphs come, so the labels left of them are
    /// done with.
    pub(super) fn any(&mut self, columns: &Range<i64>) -> bool {
        let meets = |range: &Range<i64>| columns.start < range.end && range.start < columns.end;
        if meets(&self.1) || meets(&self.2) {
            return true;
        }
        let span = |cells: &CellRect| {
            let start = i64::try_from(cells.column).unwrap_or(i64::MAX);
            start..start.saturating_add(i64::try_from(cells.columns).unwrap_or(i64::MAX))
        };
        while let Some(((cells, _), rest)) = self.0.split_first()
            && span(cells).end <= columns.start
        {
            self.0 = rest;
        }
        // The first left starts at or before any other, so if it starts past them, all do.
        self.0
            .first()
            .is_some_and(|(cells, _)| span(cells).start < columns.end)
    }
}

/// What a layer's labels draw, in the order they are drawn.
#[derive(Default)]
pub(super) struct Over {
    pub(super) rects: Vec<Rect>,
    pub(super) quads: Vec<GlyphInstance>,
}

impl Draws {
    /// Fills `rect` over everything else in the layer, as a label is, if there is room.
    /// Returns whether it did.
    fn fill_over(&mut self, rect: PixelRect, face: Face) -> bool {
        let room = self.room_for_rect();
        if room {
            self.over.rects.push(self.filled(rect, face));
        }
        room
    }

    /// Ends the layer last begun in `layers`, which are built front to back: what its labels
    /// drew goes after all of it, in a layer of its own just in front of it.
    pub(super) fn end_layer(&mut self, layers: &mut Vec<LayerDraw>) {
        if self.over.rects.is_empty() && self.over.quads.is_empty() {
            return;
        }
        let (rects, rounded, waves, images, quads) = (
            self.rects.len() as u32,
            self.rounded.len() as u32,
            self.waves.len() as u32,
            self.images.len() as u32,
            self.quads.len() as u32,
        );
        self.rects.append(&mut self.over.rects);
        self.quads.append(&mut self.over.quads);
        let labels = LayerDraw {
            rects: rects..self.rects.len() as u32,
            rounded: rounded..rounded,
            waves: waves..waves,
            images: images..images,
            quads: quads..self.quads.len() as u32,
        };
        layers.insert(layers.len().saturating_sub(1), labels);
    }
}

/// The glyphs of the label keys shaped so far, each placed in one cell from column 0. Kept
/// from frame to frame, until the font changes.
pub(super) struct Keys {
    /// By key, from the first of [`KEYS`]: where its glyphs are in `glyphs`, once shaped.
    placed: [Option<(u32, u32)>; DRAWN],
    glyphs: Vec<PlacedGlyph>,
    /// Scratch space for shaping and placing a key.
    shaped: Vec<ShapedGlyph>,
    one: Vec<PlacedGlyph>,
    placer: Placer,
}

impl Default for Keys {
    fn default() -> Self {
        Self {
            placed: [None; DRAWN],
            glyphs: Vec::new(),
            shaped: Vec::new(),
            one: Vec::new(),
            placer: Placer::default(),
        }
    }
}

impl Keys {
    /// Forgets every key's glyphs, for when the font changes.
    pub(super) fn clear(&mut self) {
        self.placed = [None; DRAWN];
        self.glyphs.clear();
    }

    /// Where the glyphs of `key` are, for [`Keys::glyph`], shaping it the first time, or `None`
    /// if it is no key kept.
    pub(super) fn get(&mut self, system: &mut dyn TextSystem, key: char) -> Option<Range<usize>> {
        let slot = if let Some(at) = CUT_MARKS.iter().position(|&mark| mark == key) {
            KEY_COUNT + 1 + at
        } else if key == SHADE {
            KEY_COUNT
        } else {
            let byte = u8::try_from(key).ok().filter(|byte| KEYS.contains(byte))?;
            usize::from(byte - KEYS.start)
        };
        if let Some((start, end)) = self.placed[slot] {
            return Some(start as usize..end as usize);
        }
        let mut text = [0; 4];
        system.shape(
            key.encode_utf8(&mut text),
            FontStyle::Regular,
            &mut self.shaped,
        );
        let one = [Grapheme {
            byte: 0,
            column: 0,
            cells: 1,
            face: Face::JumpLabel,
        }];
        let width = system.metrics().width;
        self.placer
            .place((&one, &[]), &self.shaped, width, &mut self.one);
        let start = self.glyphs.len();
        self.glyphs.extend_from_slice(&self.one);
        let end = self.glyphs.len();
        // At most a few glyphs for each of the few keys, so these never overflow.
        self.placed[slot] = Some((start as u32, end as u32));
        Some(start..end)
    }

    /// The glyph at `at`, one of what [`Keys::get`] gives, placed in column 0.
    pub(super) fn glyph(&self, at: usize) -> PlacedGlyph {
        self.glyphs[at]
    }
}

/// Draws `labels` over the text of `pane`, in `unscrolled`, its unscrolled layout, and over the
/// rest of its layer: each one's cells in its face's background, cut to the pane like the fills,
/// and its keys in its face's foreground, one a cell from its first and cut to its cells,
/// wherever the pane's view is scrolled and its cursor box is, on its row's pixels as `screen`
/// places it (ADR 0246). A label whose fill finds no room draws no key. One in [`Face::InlayHint`], a
/// breakpoint's condition behind its line (ADR 0371), has no fill, so that the line's band goes on under it.
pub(super) fn draw_labels<G: GlyphSource>(
    draws: &mut Draws,
    labels: &[(CellRect, Span<'_>)],
    (pane, unscrolled, screen): (&Pane<'_>, &Layout, &Screen),
    system: &mut dyn TextSystem,
    glyphs: &mut G,
) {
    debug_assert!(
        labels.is_sorted_by_key(|(cells, _)| (cells.row, cells.column)),
        "labels come sorted by row, then column"
    );
    let region = pane.region;
    let layout = unscrolled.with_bands(pane.bands);
    let screen = Some(screen);
    for (cells, span) in labels {
        // A label on no row of the pane shows nothing, nor do its keys past the pane's columns.
        let shown = screen.map_or(region.rows, |screen| screen.in_view(region.rows).len());
        let Some(row) = (cells.row.checked_sub(region.row)).filter(|row| *row < shown) else {
            continue;
        };
        let Some(fill) = layout.cells_px(screen, *cells) else {
            continue;
        };
        let on_row = layout.on_index_cells(screen, row);
        if span.face != Face::InlayHint && !draws.fill_over(fill, span.face) {
            return;
        }
        let columns = region.column..region.column.saturating_add(region.columns);
        for (index, key) in span.text.chars().take(cells.columns).enumerate() {
            let column = cells.column.saturating_add(index);
            if !columns.contains(&column) {
                continue;
            }
            let Some(placed) = draws.keys.get(system, key) else {
                continue;
            };
            for at in placed {
                if !draws.room_for_quad() {
                    return;
                }
                let glyph = PlacedGlyph {
                    column: column - region.column,
                    face: span.face,
                    ..draws.keys.glyph(at)
                };
                let Some(entry) = glyphs.get(system, glyph.key) else {
                    continue;
                };
                let quad = on_row.quad(row, &glyph, &entry, &draws.theme);
                if let Some(quad) = quad.and_then(|quad| quad.cut_to(fill)) {
                    draws.over.quads.push(quad);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
