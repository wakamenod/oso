//! Tests of a scaled line's rows in the shaping cache (ADR 0246): shaped by the scaled text
//! system and placed in its cells, their glyphs and marks keyed apart from the base's, shaped
//! again when kept at the other scale, and their pieces kept apart from the base's.
//!
//! Must not depend on: the GPU or `text`; fake text systems shape.

use oso_core::buffer::Buffer;
use oso_core::display_map::DisplaySnapshot;
use oso_platform::text::{
    CellMetrics, FontId, FontStyle, GlyphBitmap, GlyphId, GlyphKey, ShapedGlyph, TextSystem,
};

use super::tests::Recorder;
use super::{Rows, ShapedRow};
use crate::pane::Sprites;
use crate::sprite::{CellShape, GlyphRef, Sprite};

/// A text system of a font 1.2 times the [`Recorder`]'s: one glyph per character, 12 px apart in
/// cells 12 × 24 px, the glyph the character, which records what it shaped.
#[derive(Default)]
struct Scaled {
    shaped: Vec<String>,
}

impl TextSystem for Scaled {
    fn metrics(&self) -> CellMetrics {
        CellMetrics {
            width: 12.0,
            height: 24.0,
            ascent: 19.0,
            descent: 5.0,
            above: 0.0,
            below: 0.0,
        }
    }

    fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>) {
        self.shaped.push(text.to_owned());
        out.clear();
        for (i, (byte, c)) in text.char_indices().enumerate() {
            out.push(ShapedGlyph {
                key: GlyphKey {
                    font: FontId(style as u16),
                    glyph: GlyphId(c as u16),
                },
                cluster: byte as u32,
                x: i as f32 * 12.0,
                y: 0.0,
                advance: 12.0,
            });
        }
    }

    fn rasterize(&mut self, _key: GlyphKey) -> Option<GlyphBitmap> {
        None
    }
}

/// Rows of one buffer at one revision, so that what they keep stays kept.
fn rows() -> Rows {
    let mut rows = Rows::default();
    rows.begin(oso_core::editor::Editor::default().window().buffer(), 1);
    rows
}

/// Line `line`'s row from column 0, at slot `line`, shaped by `system`, a scaled line's if
/// `scaled`.
fn row<'r>(
    rows: &'r mut Rows,
    display: &DisplaySnapshot,
    line: usize,
    (system, scaled): (&mut dyn TextSystem, bool),
) -> &'r ShapedRow {
    let place = (None, Some(line));
    rows.view_row(
        display,
        (line, 0..128),
        place,
        (None, None),
        (system, scaled),
    )
}

#[test]
fn a_scaled_row_is_shaped_by_the_scaled_system_in_its_cells_and_keyed_apart() {
    let buffer = Buffer::from_text("t", "ab\n");
    let display = buffer.display();
    let (mut base, mut scaled) = (Recorder::default(), Scaled::default());
    let mut rows = rows();
    let shaped = row(&mut rows, &display, 0, (&mut scaled, true));
    assert_eq!(scaled.shaped, ["ab"]);
    assert!(base.shaped.is_empty(), "the base system shapes none of it");
    // Each glyph in its own 12 px cell, as the scaled system advances it.
    let placed: Vec<_> = (shaped.glyphs.iter())
        .map(|g| (g.column, g.offset))
        .collect();
    assert_eq!(placed, [(0, [0.0, 0.0]), (1, [0.0, 0.0])]);
    let key = GlyphKey {
        font: FontId(0),
        glyph: GlyphId(u16::from(b'a')),
    };
    assert_eq!(shaped.glyphs[0].key, GlyphRef::ScaledFont(key));
    // The same glyph of the base system is another of the atlas's keys.
    let shaped = row(&mut rows, &display, 0, (&mut base, false));
    assert_eq!(shaped.glyphs[0].key, GlyphRef::Font(key));
    assert_ne!(GlyphRef::Font(key), GlyphRef::Font(key).scaled());
}

#[test]
fn a_row_kept_at_the_other_scale_is_shaped_again() {
    let buffer = Buffer::from_text("t", "ab\n");
    let display = buffer.display();
    let (mut base, mut scaled) = (Recorder::default(), Scaled::default());
    let mut rows = rows();
    row(&mut rows, &display, 0, (&mut base, false));
    assert_eq!(rows.shaped_count(), 1);
    row(&mut rows, &display, 0, (&mut scaled, true));
    assert_eq!(rows.shaped_count(), 2, "a heading now");
    assert_eq!(scaled.shaped, ["ab"]);
    row(&mut rows, &display, 0, (&mut scaled, true));
    assert_eq!(rows.shaped_count(), 2, "kept at its scale");
    let shaped = row(&mut rows, &display, 0, (&mut base, false));
    assert!(matches!(shaped.glyphs[0].key, GlyphRef::Font(_)));
    assert_eq!(rows.shaped_count(), 3, "no longer a heading");
}

#[test]
fn a_scaled_rows_pieces_are_kept_apart_from_the_bases() {
    // An escape cuts the line into pieces, each kept by its text.
    let buffer = Buffer::from_text("t", "a\u{202e}b\na\u{202e}b\n");
    let display = buffer.display();
    let (mut base, mut scaled) = (Recorder::default(), Scaled::default());
    let mut rows = rows();
    row(&mut rows, &display, 0, (&mut base, false));
    assert_eq!(base.shaped, ["a", "U+202E", "b"]);
    row(&mut rows, &display, 1, (&mut scaled, true));
    assert_eq!(
        scaled.shaped,
        ["a", "U+202E", "b"],
        "none of the base's pieces is taken"
    );
    // Shaped again at each scale, the row takes the pieces kept at that scale.
    row(&mut rows, &display, 1, (&mut base, false));
    row(&mut rows, &display, 1, (&mut scaled, true));
    assert_eq!(rows.shaped_count(), 4);
    assert_eq!((base.shaped.len(), scaled.shaped.len()), (3, 3));
}

#[test]
fn a_mark_on_a_scaled_row_is_keyed_at_its_scale_and_keeps_it_when_cut() {
    let buffer = Buffer::from_text("t", "◆ a\n");
    let mut rows = rows();
    rows.set_sprites(&Sprites {
        placeholders: true,
        marks: &[0],
        boxes: &[],
        ..Sprites::default()
    });
    let shaped = row(
        &mut rows,
        &buffer.display(),
        0,
        (&mut Scaled::default(), true),
    );
    let key = shaped.glyphs[0].key;
    assert_eq!(key, GlyphRef::ScaledSprite(Sprite::Review, 2));
    assert_eq!(key.sprite(), Some((Sprite::Review, 2)));
    // Kept to its own cell, as where it cannot spill, it stays a scaled mark.
    assert_eq!(key.with_cells(1), GlyphRef::ScaledSprite(Sprite::Review, 1));
}

#[test]
fn a_box_character_on_a_scaled_row_is_keyed_at_its_scale() {
    let buffer = Buffer::from_text("t", "│\n");
    let mut system = Scaled::default();
    let mut rows = rows();
    let shaped = row(&mut rows, &buffer.display(), 0, (&mut system, true));
    let shape = CellShape::of('│').unwrap();
    assert_eq!(shaped.glyphs[0].key, GlyphRef::ScaledCell(shape));
}
