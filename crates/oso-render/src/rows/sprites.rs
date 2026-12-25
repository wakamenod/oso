//! Marks drawn as images in a row (ADR 0231), and box drawing and block elements drawn as shapes
//! the size of their cell: each in place of its grapheme's glyphs.
//!
//! Must not depend on: the GPU or `text`.

use crate::grid::{Grapheme, PlacedGlyph};
use crate::pane::{Face, Sprites};
use crate::sprite::{CellShape, GlyphRef, Icon, Sprite};

/// [`Sprites`], kept: whether a fold's placeholder draws as a mark, the bytes of the marks
/// and of the boxes drawn as images, which marks turn, and the icons drawn over blanks. The step of
/// those that turn goes in as a row is drawn, and the bars over a view's blanks are no row's, so
/// neither is kept.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct SpriteRule {
    pub(super) placeholders: bool,
    pub(super) marks: Vec<usize>,
    pub(super) turning: Vec<usize>,
    pub(super) boxes: Vec<usize>,
    pub(super) icons: Vec<(usize, Icon, Face)>,
}

impl SpriteRule {
    /// Becomes `sprites`. Whether it changed.
    pub(super) fn set(&mut self, sprites: &Sprites<'_>) -> bool {
        let same = self.placeholders == sprites.placeholders
            && self.marks[..] == *sprites.marks
            && self.turning[..] == *sprites.turning
            && self.boxes[..] == *sprites.boxes
            && self.icons[..] == *sprites.icons;
        if !same {
            self.placeholders = sprites.placeholders;
            self.marks.clear();
            self.marks.extend_from_slice(sprites.marks);
            self.turning.clear();
            self.turning.extend_from_slice(sprites.turning);
            self.boxes.clear();
            self.boxes.extend_from_slice(sprites.boxes);
            self.icons.clear();
            self.icons.extend_from_slice(sprites.icons);
        }
        !same
    }
}

/// Puts each mark of `sprites`, a grapheme's index and its mark, in place of the glyphs of its
/// grapheme in `glyphs`: one glyph over the grapheme's cells. A mark's grapheme is a piece of
/// its own, so its glyphs are those at its column. `glyphs` stay sorted by column.
///
/// A mark that [spills](Sprite::spills) followed by a plain space in `text` has room for one
/// cell more: drawing lets it spill there, larger, where that cell allows (ADR 0231). It still
/// takes its own cells.
pub(super) fn place_sprites(
    text: &str,
    graphemes: &[Grapheme],
    sprites: &[(usize, Sprite)],
    glyphs: &mut Vec<PlacedGlyph>,
) {
    if sprites.is_empty() {
        return;
    }
    for &(index, sprite) in sprites {
        let Some(grapheme) = graphemes.get(index) else {
            continue;
        };
        glyphs.retain(|glyph| glyph.column != grapheme.column);
        let cells = grapheme.cells.max(1);
        let room = cells + u32::from(sprite.spills() && space_after(text, graphemes, index));
        let at = glyphs.partition_point(|glyph| glyph.column < grapheme.column);
        glyphs.insert(
            at,
            PlacedGlyph {
                key: GlyphRef::Sprite(sprite, room),
                column: grapheme.column,
                cells,
                offset: [0.0, 0.0],
                face: grapheme.face,
            },
        );
    }
}

/// Whether the grapheme after the one at `index` is a plain space in the next cell.
fn space_after(text: &str, graphemes: &[Grapheme], index: usize) -> bool {
    let (Some(grapheme), Some(next)) = (graphemes.get(index), graphemes.get(index + 1)) else {
        return false;
    };
    let end = graphemes
        .get(index + 2)
        .map_or(text.len(), |after| after.byte as usize);
    next.column == grapheme.column + grapheme.cells.max(1) as usize
        && next.cells == 1
        && text.get(next.byte as usize..end) == Some(" ")
}

/// The first byte in UTF-8 of every character a [`CellShape`] draws.
const SHAPES_LEAD: u8 = 0xE2;

/// Puts a shape the size of its cell in place of the glyphs of each grapheme of `text` that is
/// one box drawing or block element character of one cell. One with a mark on it keeps its
/// glyphs, and so does one the font drew as a run with its neighbours.
pub(super) fn place_shapes(text: &str, graphemes: &[Grapheme], glyphs: &mut Vec<PlacedGlyph>) {
    if !text.as_bytes().contains(&SHAPES_LEAD) {
        return;
    }
    let shape_at = |column: usize| {
        let index = (graphemes.binary_search_by_key(&column, |grapheme| grapheme.column)).ok()?;
        let grapheme = graphemes[index];
        let end = (graphemes.get(index + 1)).map_or(text.len(), |next| next.byte as usize);
        let mut characters = text.get(grapheme.byte as usize..end)?.chars();
        let shape = CellShape::of(characters.next()?)?;
        (grapheme.cells == 1 && characters.next().is_none()).then_some(shape)
    };
    let mut shaped = None;
    glyphs.retain_mut(|glyph| {
        let Some(shape) = shape_at(glyph.column).filter(|_| glyph.cells == 1) else {
            return true;
        };
        glyph.key = GlyphRef::Cell(shape);
        glyph.offset = [0.0, 0.0];
        // One shape, whatever number of glyphs the font drew it with.
        shaped.replace(glyph.column) != Some(glyph.column)
    });
}
