//! Where a chip's glyphs go: each cluster of its text in the cells it takes, as the renderer
//! places a row's (ADR 0036), whatever the font's own advance is. A cell is that advance in
//! whole pixels, so glyphs left at their own pens drift from their cells along a row.
//!
//! Must not depend on: pictures, pages or the window layer.

use std::ops::Range;

use oso_core::display_map::text_clusters;
use oso_platform::text::{FontStyle, GlyphKey, ShapedGlyph, TextSystem};

/// A glyph in its cells.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Placed {
    pub(super) key: GlyphKey,
    /// The cells of what it draws: a cluster's, or those of several that a ligature joins.
    pub(super) cells: Range<usize>,
    /// Its pen in pixels, from the left of the text's column 0.
    pub(super) x: f32,
    /// Its pen above the baseline, in pixels.
    pub(super) y: f32,
}

/// What `system` shaped as one unit: its cells, its leftmost pen and its advance.
struct Unit {
    byte: usize,
    cells: Range<usize>,
    x: f32,
    advance: f32,
}

/// Puts the glyphs of `text` from column `column` into `out`, by `system` in `style`, each unit
/// centered in its cells, and gives the column after them.
pub(super) fn place(
    system: &mut dyn TextSystem,
    (text, style): (&str, FontStyle),
    column: usize,
    out: &mut Vec<Placed>,
) -> usize {
    out.clear();
    let mut drawn = String::with_capacity(text.len());
    let mut runs: Vec<(usize, Range<usize>)> = Vec::new();
    let mut end = column;
    for cluster in text_clusters(text, column) {
        end = cluster.column + cluster.cells;
        cluster.for_each_run(|run| {
            runs.push((drawn.len(), run.column..run.column + run.cells));
            drawn.push_str(run.text);
        });
    }
    let mut glyphs = Vec::new();
    system.shape(&drawn, style, &mut glyphs);
    let at = |glyph: &ShapedGlyph| {
        let after = runs.partition_point(|(byte, _)| *byte <= glyph.cluster as usize);
        after.saturating_sub(1)
    };
    let mut starts = vec![false; runs.len()];
    for glyph in &glyphs {
        if let Some(start) = starts.get_mut(at(glyph)) {
            *start = true;
        }
    }
    // A cluster no glyph starts at is drawn by the glyphs before it, as in a ligature.
    let mut units: Vec<Unit> = Vec::with_capacity(runs.len());
    for ((byte, cells), start) in runs.iter().zip(starts) {
        match units.last_mut() {
            Some(unit) if !start => unit.cells.end = cells.end,
            _ => units.push(Unit {
                byte: *byte,
                cells: cells.clone(),
                x: f32::INFINITY,
                advance: 0.0,
            }),
        }
    }
    let unit_of = |units: &[Unit], glyph: &ShapedGlyph| {
        let after = units.partition_point(|unit| unit.byte <= glyph.cluster as usize);
        after.saturating_sub(1)
    };
    for glyph in &glyphs {
        let index = unit_of(&units, glyph);
        if let Some(unit) = units.get_mut(index) {
            unit.x = unit.x.min(glyph.x);
            unit.advance += glyph.advance;
        }
    }
    let width = system.metrics().width;
    for glyph in &glyphs {
        let Some(unit) = units.get(unit_of(&units, glyph)) else {
            continue;
        };
        let room = unit.cells.len() as f32 * width - unit.advance;
        out.push(Placed {
            key: glyph.key,
            cells: unit.cells.clone(),
            x: unit.cells.start as f32 * width + (glyph.x - unit.x + room / 2.0).round(),
            y: glyph.y,
        });
    }
    end
}

#[cfg(test)]
mod tests {
    use oso_platform::text::{
        CellMetrics, FontId, FontRequest, FontStyle, GlyphBitmap, GlyphId, GlyphKey,
        NullTextSystem, ShapedGlyph, TextSystem,
    };

    use super::{Placed, place};

    /// Cells 8 pixels wide of a font whose letters are 8.4, and its wide characters 14. It joins
    /// `=>` into one glyph, and draws a combining acute as one of its own.
    struct Wide;

    impl TextSystem for Wide {
        fn metrics(&self) -> CellMetrics {
            let request = FontRequest {
                families: &[],
                size_pt: 13.0,
                line_height: None,
                ligatures: true,
            };
            CellMetrics {
                width: 8.0,
                ..NullTextSystem::new(&request, 1.0).metrics()
            }
        }

        fn shape(&mut self, text: &str, _: FontStyle, out: &mut Vec<ShapedGlyph>) {
            out.clear();
            let mut x = 0.0;
            for (cluster, c) in text.char_indices() {
                if c == '>' && text[..cluster].ends_with('=') {
                    continue;
                }
                let advance = match c {
                    '=' => 16.8,
                    '\u{301}' => 0.0,
                    _ if c.is_ascii() => 8.4,
                    _ => 14.0,
                };
                out.push(ShapedGlyph {
                    key: GlyphKey {
                        font: FontId(0),
                        glyph: GlyphId(0),
                    },
                    cluster: u32::try_from(cluster).unwrap(),
                    x,
                    y: 0.0,
                    advance,
                });
                x += advance;
            }
        }

        fn rasterize(&mut self, _: GlyphKey) -> Option<GlyphBitmap> {
            None
        }
    }

    #[test]
    fn a_wide_character_a_ligature_and_a_mark_keep_their_cells() {
        let mut placed: Vec<Placed> = Vec::new();
        let text = "ab\u{65e5}=>e\u{301}c";
        let end = place(&mut Wide, (text, FontStyle::Regular), 3, &mut placed);
        assert_eq!(end, 3 + 8);
        let cells: Vec<_> = placed.iter().map(|glyph| glyph.cells.clone()).collect();
        assert_eq!(cells, [3..4, 4..5, 5..7, 7..9, 9..10, 9..10, 10..11]);
        let pens: Vec<_> = placed.iter().map(|glyph| glyph.x).collect();
        // The narrow wide character is centered in its two cells, the mark after its letter.
        assert_eq!(pens, [24.0, 32.0, 41.0, 56.0, 72.0, 80.0, 80.0]);
    }
}
