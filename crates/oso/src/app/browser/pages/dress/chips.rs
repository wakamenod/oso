//! The pictures of the chips over a web page (ADR 0313, section 1): a row of text in the
//! theme's faces on a fill, shaped and rasterized by oso's own text system, Core Text in oso's
//! font, then made the RGBA the window layer shows over the page's view.
//!
//! Must not depend on: the browser, CEF or the window layer; it makes pixels and nothing else.
//!
//! - A chip is one row, a cell's width of fill at each end, as tall as a row of the grid, its
//!   corners rounded by half its height, so it reads as ADR 0300's pill.
//! - A coverage glyph is blended over the fill in sRGB, as the renderer blends text; a colour
//!   glyph, as an emoji, is put over it as it is.

use oso_platform::text::{FontStyle, GlyphFormat, ShapedGlyph, TextSystem};

/// A run of a chip's text, in one colour: sRGB bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run<'a> {
    pub(super) text: &'a str,
    pub(super) colour: [u8; 3],
}

/// A chip's picture: `width` x `height` pixels of RGBA, premultiplied, row by row from the top,
/// meant to be shown with its corners rounded by `radius` pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Picture {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) radius: u32,
    pub(super) rgba: Vec<u8>,
}

/// The widest a chip is drawn, in pixels, whatever its text: a site's title cannot make one
/// that costs much memory.
const MOST_WIDTH: u32 = 4096;

/// `runs` on `fill`, by `system`, at most `most` pixels wide, its text cut at its end where it
/// is wider. `None` when there is no text, or no room for a cell.
pub(super) fn paint(
    system: &mut dyn TextSystem,
    runs: &[Run<'_>],
    fill: [u8; 3],
    most: u32,
) -> Option<Picture> {
    let metrics = system.metrics();
    let pad = whole(metrics.width);
    let height = whole(metrics.height).max(1);
    let most = most.min(MOST_WIDTH);
    let mut shaped: Vec<(Vec<ShapedGlyph>, [u8; 3])> = Vec::with_capacity(runs.len());
    let mut pen = 0.0_f32;
    for run in runs.iter().filter(|run| !run.text.is_empty()) {
        let mut glyphs = Vec::new();
        system.shape(run.text, FontStyle::Regular, &mut glyphs);
        let start = pen;
        let end = glyphs
            .iter()
            .map(|glyph| glyph.x + glyph.advance)
            .fold(0.0_f32, f32::max);
        for glyph in &mut glyphs {
            glyph.x += start;
        }
        pen = start + end;
        shaped.push((glyphs, run.colour));
    }
    if pen <= 0.0 {
        return None;
    }
    let width = (whole(pen) + 2 * pad).min(most);
    if width <= 2 * pad {
        return None;
    }
    let mut picture = Picture {
        width,
        height,
        radius: height / 2,
        rgba: [fill[0], fill[1], fill[2], 255].repeat((width * height) as usize),
    };
    let baseline = metrics.ascent;
    // A glyph whose advance would end in the end's fill is not drawn, where the chip was cut:
    // it ends in its fill. Its picture may reach a pixel or two past its advance, as it does.
    let room = (width - 2 * pad) as f32 + 0.5;
    for (glyphs, colour) in &shaped {
        for glyph in glyphs {
            if glyph.x + glyph.advance > room {
                continue;
            }
            let Some(bitmap) = system.rasterize(glyph.key) else {
                continue;
            };
            let left = pad as f32 + glyph.x;
            let x = left.round() as i64 + i64::from(bitmap.left);
            let y = (baseline - glyph.y).round() as i64 - i64::from(bitmap.top);
            put(&mut picture, &bitmap, (x, y), *colour);
        }
    }
    Some(picture)
}

/// Puts `bitmap` into `picture` with its top left at `at`, a coverage glyph in `colour`;
/// what falls outside is left out.
fn put(
    picture: &mut Picture,
    bitmap: &oso_platform::text::GlyphBitmap,
    (x, y): (i64, i64),
    colour: [u8; 3],
) {
    let bytes = bitmap.format.bytes_per_pixel();
    for row in 0..i64::from(bitmap.height) {
        let to_row = y + row;
        if to_row < 0 || to_row >= i64::from(picture.height) {
            continue;
        }
        for column in 0..i64::from(bitmap.width) {
            let to_column = x + column;
            if to_column < 0 || to_column >= i64::from(picture.width) {
                continue;
            }
            let from = (row * i64::from(bitmap.width) + column) as usize * bytes;
            let to = (to_row * i64::from(picture.width) + to_column) as usize * 4;
            let Some(pixel) = picture.rgba.get_mut(to..to + 3) else {
                continue;
            };
            match bitmap.format {
                GlyphFormat::Coverage => {
                    let cover = bitmap.data.get(from).copied().unwrap_or(0);
                    for (channel, ink) in pixel.iter_mut().zip(colour) {
                        *channel = over(ink, cover, *channel);
                    }
                }
                GlyphFormat::Color => {
                    let Some(source) = bitmap.data.get(from..from + 4) else {
                        continue;
                    };
                    let alpha = u16::from(source[3]);
                    for (channel, &ink) in pixel.iter_mut().zip(source) {
                        // Premultiplied: the source's colour plus what its alpha leaves.
                        let under = u16::from(*channel) * (255 - alpha) / 255;
                        *channel = u8::try_from(u16::from(ink) + under).unwrap_or(u8::MAX);
                    }
                }
            }
        }
    }
}

/// `ink` at `cover` of 255 over `under`, in sRGB.
fn over(ink: u8, cover: u8, under: u8) -> u8 {
    let cover = u32::from(cover);
    let mixed = (u32::from(ink) * cover + u32::from(under) * (255 - cover) + 127) / 255;
    u8::try_from(mixed).unwrap_or(u8::MAX)
}

/// A length in pixels, as a whole number of them, rounded up.
fn whole(pixels: f32) -> u32 {
    if pixels.is_finite() && pixels > 0.0 {
        pixels.ceil().min(f32::from(u16::MAX)) as u32
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use oso_platform::text::{
        CellMetrics, FontId, FontStyle, GlyphBitmap, GlyphFormat, GlyphId, GlyphKey, ShapedGlyph,
        TextSystem,
    };

    use super::{Run, over, paint};

    /// Cells 8 x 16, ascent 12; each character a glyph 8 wide, a 2 x 2 block of full coverage
    /// at its pen, its top 4 over the baseline, but a space, which draws nothing.
    struct Blocks;

    impl TextSystem for Blocks {
        fn metrics(&self) -> CellMetrics {
            CellMetrics {
                width: 8.0,
                height: 16.0,
                ascent: 12.0,
                descent: 4.0,
            }
        }

        fn shape(&mut self, text: &str, _: FontStyle, out: &mut Vec<ShapedGlyph>) {
            out.clear();
            for (at, (cluster, c)) in text.char_indices().enumerate() {
                out.push(ShapedGlyph {
                    key: GlyphKey {
                        font: FontId(0),
                        glyph: GlyphId(match c {
                            ' ' => 0,
                            'w' => 2,
                            _ => 1,
                        }),
                    },
                    cluster: u32::try_from(cluster).unwrap(),
                    x: 8.0 * at as f32,
                    y: 0.0,
                    advance: 8.0,
                });
            }
        }

        fn rasterize(&mut self, key: GlyphKey) -> Option<GlyphBitmap> {
            match key.glyph.0 {
                1 => Some(GlyphBitmap {
                    width: 2,
                    height: 2,
                    left: 0,
                    top: 4,
                    format: GlyphFormat::Coverage,
                    data: vec![255; 4],
                }),
                // A glyph whose picture reaches 3 pixels past its advance, as at 1x.
                2 => Some(GlyphBitmap {
                    width: 11,
                    height: 1,
                    left: 0,
                    top: 4,
                    format: GlyphFormat::Coverage,
                    data: vec![255; 11],
                }),
                _ => None,
            }
        }
    }

    const FILL: [u8; 3] = [10, 20, 30];
    const INK: [u8; 3] = [200, 100, 50];

    fn pixel(picture: &super::Picture, x: u32, y: u32) -> [u8; 4] {
        let at = ((y * picture.width + x) * 4) as usize;
        picture.rgba[at..at + 4].try_into().unwrap()
    }

    #[test]
    fn a_chip_is_a_row_tall_with_a_cell_of_fill_at_each_end_and_round_ends() {
        let runs = [Run {
            text: "ab c",
            colour: INK,
        }];
        let picture = paint(&mut Blocks, &runs, FILL, 1000).unwrap();
        assert_eq!((picture.width, picture.height, picture.radius), (48, 16, 8));
        assert_eq!(picture.rgba.len(), 48 * 16 * 4);
        // The fill, opaque, where no glyph is: the ends, and under the space.
        assert_eq!(pixel(&picture, 0, 0), [10, 20, 30, 255]);
        assert_eq!(pixel(&picture, 47, 15), [10, 20, 30, 255]);
        assert_eq!(pixel(&picture, 8 + 16, 8), [10, 20, 30, 255]);
        // Each glyph's block at its pen, after the end's cell, its top 4 over the baseline.
        for pen in [8, 16, 32] {
            assert_eq!(pixel(&picture, pen, 8), [200, 100, 50, 255], "{pen}");
            assert_eq!(pixel(&picture, pen + 1, 9), [200, 100, 50, 255], "{pen}");
            assert_eq!(pixel(&picture, pen, 7), [10, 20, 30, 255], "{pen}");
        }
    }

    #[test]
    fn each_run_is_drawn_in_its_colour_after_the_one_before() {
        let other = [0, 255, 0];
        let runs = [
            Run {
                text: "a",
                colour: INK,
            },
            Run {
                text: "",
                colour: FILL,
            },
            Run {
                text: "b",
                colour: other,
            },
        ];
        let picture = paint(&mut Blocks, &runs, FILL, 1000).unwrap();
        assert_eq!(picture.width, 32);
        assert_eq!(pixel(&picture, 8, 8), [200, 100, 50, 255]);
        assert_eq!(pixel(&picture, 16, 8), [0, 255, 0, 255]);
    }

    #[test]
    fn a_chip_wider_than_its_room_is_cut_and_ends_in_its_fill() {
        let runs = [Run {
            text: "abcdef",
            colour: INK,
        }];
        let picture = paint(&mut Blocks, &runs, FILL, 40).unwrap();
        assert_eq!(picture.width, 40);
        // Three glyphs fit before the end's cell; the fourth, at 32, would reach into it.
        assert_eq!(pixel(&picture, 24, 8), [200, 100, 50, 255]);
        assert_eq!(pixel(&picture, 32, 8), [10, 20, 30, 255]);
    }

    #[test]
    fn the_last_glyph_is_drawn_though_its_picture_reaches_past_its_advance() {
        let runs = [Run {
            text: "aw",
            colour: INK,
        }];
        let picture = paint(&mut Blocks, &runs, FILL, 1000).unwrap();
        assert_eq!(picture.width, 32);
        // Into the end's fill, as its picture is.
        assert_eq!(pixel(&picture, 16, 8), [200, 100, 50, 255]);
        assert_eq!(pixel(&picture, 26, 8), [200, 100, 50, 255]);
    }

    #[test]
    fn no_text_or_no_room_makes_no_chip() {
        let empty = [Run {
            text: "",
            colour: INK,
        }];
        assert_eq!(paint(&mut Blocks, &empty, FILL, 1000), None);
        let text = [Run {
            text: "a",
            colour: INK,
        }];
        assert_eq!(paint(&mut Blocks, &text, FILL, 16), None);
    }

    #[test]
    fn coverage_mixes_the_ink_over_the_fill() {
        assert_eq!(over(200, 255, 10), 200);
        assert_eq!(over(200, 0, 10), 10);
        assert_eq!(over(255, 128, 0), 128);
    }
}
