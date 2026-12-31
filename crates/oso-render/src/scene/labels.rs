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
//! - What the debugger shows behind a line alone can have any character (ADR 0371), each in the cells
//!   that a buffer's text gives it. Those are kept the same way, but for [`OTHERS`] at most. One that
//!   a buffer's text would not draw as it is draws no glyph, in one cell.
//! - What the labels draw is held back while their layer is built ([`Over`]), and goes in a
//!   layer of its own just in front of it, so no glyph of another row or pane paints over a
//!   label.

use std::collections::HashMap;
use std::ops::Range;

use oso_core::display_map::cell::{CellKind, classify};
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

/// The most other characters that are kept; past it all are shaped anew as they come.
const OTHERS: usize = 512;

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
    /// The same of other characters.
    others: HashMap<char, (u32, u32)>,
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
            others: HashMap::new(),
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
        self.others.clear();
        self.glyphs.clear();
    }

    /// Where the glyphs of `key` are, for [`Keys::glyph`], shaping it the first time, or `None`
    /// if it is none of [`DRAWN`].
    pub(super) fn get(&mut self, system: &mut dyn TextSystem, key: char) -> Option<Range<usize>> {
        slot_of(key).map(|_| self.any(system, key, 1))
    }

    /// As [`Keys::get`], of any character, which takes `cells` cells.
    fn any(&mut self, system: &mut dyn TextSystem, key: char, cells: u32) -> Range<usize> {
        let slot = slot_of(key);
        let known = match slot {
            Some(slot) => self.placed[slot],
            None => self.others.get(&key).copied(),
        };
        if let Some((start, end)) = known {
            return start as usize..end as usize;
        }
        if slot.is_none() && self.others.len() >= OTHERS {
            self.clear();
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
            cells,
            face: Face::JumpLabel,
        }];
        let width = system.metrics().width;
        self.placer
            .place((&one, &[]), &self.shaped, width, &mut self.one);
        let start = self.glyphs.len();
        self.glyphs.extend_from_slice(&self.one);
        let end = self.glyphs.len();
        // At most a few glyphs for each of the few keys, so these never overflow.
        let at = (start as u32, end as u32);
        match slot {
            Some(slot) => self.placed[slot] = Some(at),
            None => {
                self.others.insert(key, at);
            }
        }
        start..end
    }

    /// The glyph at `at`, one of what [`Keys::get`] gives, placed in column 0.
    pub(super) fn glyph(&self, at: usize) -> PlacedGlyph {
        self.glyphs[at]
    }
}

/// Where `key` is kept among [`KEYS`], [`SHADE`] and [`CUT_MARKS`], if it is one of them.
fn slot_of(key: char) -> Option<usize> {
    if let Some(at) = CUT_MARKS.iter().position(|&mark| mark == key) {
        return Some(KEY_COUNT + 1 + at);
    }
    if key == SHADE {
        return Some(KEY_COUNT);
    }
    let byte = u8::try_from(key).ok().filter(|byte| KEYS.contains(byte))?;
    Some(usize::from(byte - KEYS.start))
}

/// How many cells `key` takes, and whether it draws a glyph there: one of [`DRAWN`], or with `any` whatever a
/// buffer's text would draw as it is.
fn cells_of(key: char, any: bool) -> (u32, bool) {
    if slot_of(key).is_some() {
        return (1, true);
    }
    match classify(key.encode_utf8(&mut [0; 4])) {
        // A character takes two cells at most.
        (CellKind::Text, cells @ 1..=2) if any => (cells as u32, key != ' '),
        _ => (1, false),
    }
}

/// Draws `labels` over the text of `pane`, in `unscrolled`, its unscrolled layout, and over the
/// rest of its layer: each one's cells in its face's background, cut to the pane like the fills,
/// and its keys in its face's foreground, one after another from its first cell and cut to its cells,
/// wherever the pane's view is scrolled and its cursor box is, on its row's pixels as `screen`
/// places it (ADR 0246). A label whose fill finds no room draws no key. What the debugger
/// shows behind a line (ADR 0371), in [`Face::InlayHint`] or [`Face::SessionAlert`], has no fill, so that the
/// line's band goes on under it.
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
        let bare = matches!(span.face, Face::InlayHint | Face::SessionAlert);
        if !bare && !draws.fill_over(fill, span.face) {
            return;
        }
        let columns = region.column..region.column.saturating_add(region.columns);
        let mut next = cells.column;
        let end = cells.column.saturating_add(cells.columns);
        for key in span.text.chars() {
            let (column, (cells, draws_one)) = (next, cells_of(key, bare));
            next = next.saturating_add(cells as usize);
            if next > end {
                break;
            }
            if !draws_one || !columns.contains(&column) {
                continue;
            }
            for at in draws.keys.any(system, key, cells) {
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
