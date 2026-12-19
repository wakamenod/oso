//! The pictures of the chips over a web page (ADR 0313, section 1): a row of text in the
//! theme's faces on a fill, shaped and rasterized by oso's own text system, Core Text in oso's
//! font, then made the RGBA the window layer shows over the page's view.
//!
//! Must not depend on: the browser, CEF or the window layer; it makes pixels and nothing else.
//!
//! - A chip is one row, a cell's width of fill at each end, as tall as a row of the grid, its
//!   corners rounded by half its height, so it reads as ADR 0300's pill.
//! - The ask line's chip places each piece of its text at its own cell, so that its cursor's box
//!   and its composition's underlines are where the input method is told they are (ADR 0323).
//! - A coverage glyph is blended over the fill in sRGB, as the renderer blends text; a colour
//!   glyph, as an emoji, is put over it as it is.

use std::ops::Range;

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
            put(&mut picture, &bitmap, (x, y), &(0..i64::MAX), *colour);
        }
    }
    Some(picture)
}

/// A toast's panel over a page (ADR 0323): `size`, its width and height in pixels, of `fill`,
/// with an edge one pixel wide in `edge` just inside it, its corners rounded by half a row as a
/// float's are (ADR 0299), and `rows` of runs by `system`, a row each, from a cell in. What does
/// not fit its width is left out. `None` when it has no room for a cell.
pub(super) fn paint_panel(
    system: &mut dyn TextSystem,
    rows: &[Vec<Run<'_>>],
    (fill, edge): ([u8; 3], [u8; 3]),
    (width, height): (u32, u32),
) -> Option<Picture> {
    let metrics = system.metrics();
    let pad = whole(metrics.width);
    let row_height = whole(metrics.height).max(1);
    let (width, height) = (width.min(MOST_WIDTH), height.min(MOST_WIDTH));
    if width <= 2 * pad || height == 0 {
        return None;
    }
    let radius = row_height / 2;
    let mut picture = Picture {
        width,
        height,
        radius,
        rgba: [fill[0], fill[1], fill[2], 255].repeat((width * height) as usize),
    };
    outline(&mut picture, edge);
    let room = (width - 2 * pad) as f32 + 0.5;
    let mut glyphs = Vec::new();
    for (index, runs) in rows.iter().enumerate() {
        let baseline = metrics.ascent + (index as u32 * row_height) as f32;
        let mut pen = 0.0_f32;
        for run in runs.iter().filter(|run| !run.text.is_empty()) {
            system.shape(run.text, FontStyle::Regular, &mut glyphs);
            let start = pen;
            for glyph in &glyphs {
                pen = pen.max(start + glyph.x + glyph.advance);
                if start + glyph.x + glyph.advance > room {
                    continue;
                }
                let Some(bitmap) = system.rasterize(glyph.key) else {
                    continue;
                };
                let left = pad as f32 + start + glyph.x;
                let x = left.round() as i64 + i64::from(bitmap.left);
                let y = (baseline - glyph.y).round() as i64 - i64::from(bitmap.top);
                put(&mut picture, &bitmap, (x, y), &(0..i64::MAX), run.colour);
            }
        }
    }
    Some(picture)
}

/// An ask line as its chip shows it (ADR 0323, section 4), in cells from its panel's left.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Line {
    /// Filled behind the text, each in its colour.
    pub(super) fills: Vec<(Range<usize>, [u8; 3])>,
    /// Its text, each piece at the cell it starts at.
    pub(super) texts: Vec<(usize, String, [u8; 3])>,
    /// Its cursor's box, and the colours of the text on it and of the box.
    pub(super) caret: Option<(Range<usize>, [u8; 3], [u8; 3])>,
    /// A composition's cells, those of the segment being converted, and their lines' colour.
    pub(super) composed: Option<(Composed, [u8; 3])>,
}

/// The cells of a composition, and those of the segment being converted in it.
pub(super) type Composed = (Range<usize>, Option<Range<usize>>);

/// The ask line's panel over a page, of `fill` and with an edge in `edge`, as
/// [`paint_panel`]'s, with `line` on it by `system`. `None` when it has no room for a cell.
pub(super) fn paint_line(
    system: &mut dyn TextSystem,
    line: &Line,
    colours: ([u8; 3], [u8; 3]),
    size: (u32, u32),
) -> Option<Picture> {
    let mut picture = paint_panel(system, &[], colours, size)?;
    let metrics = system.metrics();
    let (width, height) = (i64::from(picture.width), i64::from(picture.height));
    let pixel = |column: usize| (column as f32 * metrics.width).round() as i64;
    let pixels = |cells: &Range<usize>| pixel(cells.start)..pixel(cells.end);
    for (cells, colour) in &line.fills {
        // Inside the edge, which stays whole.
        fill_rect(&mut picture, pixels(cells), 1..height - 1, *colour);
    }
    let mut glyphs = Vec::new();
    let mut texts = |picture: &mut Picture, clip: &Range<i64>, over: Option<[u8; 3]>| {
        for (column, text, colour) in &line.texts {
            system.shape(text, FontStyle::Regular, &mut glyphs);
            for glyph in &glyphs {
                let Some(bitmap) = system.rasterize(glyph.key) else {
                    continue;
                };
                let left = *column as f32 * metrics.width + glyph.x;
                let x = left.round() as i64 + i64::from(bitmap.left);
                let y = (metrics.ascent - glyph.y).round() as i64 - i64::from(bitmap.top);
                put(picture, &bitmap, (x, y), clip, over.unwrap_or(*colour));
            }
        }
    };
    texts(&mut picture, &(0..width), None);
    if let Some(((all, segment), colour)) = &line.composed {
        let thin = i64::from(whole(metrics.point()).max(1));
        // As far from the baseline as oso's own underlines are.
        let bottom = height - i64::from(whole(metrics.below));
        let lines = [(Some(all), thin), (segment.as_ref(), 2 * thin)];
        for (cells, thick) in lines
            .iter()
            .filter_map(|(cells, thick)| cells.zip(Some(thick)))
        {
            fill_rect(&mut picture, pixels(cells), bottom - thick..bottom, *colour);
        }
    }
    if let Some((cells, on, colour)) = &line.caret {
        let clip = pixels(cells);
        fill_rect(&mut picture, clip.clone(), 0..height, *colour);
        texts(&mut picture, &clip, Some(*on));
    }
    Some(picture)
}

/// Fills `columns` and `rows` of `picture`, in pixels, with `colour`, where they are in it.
fn fill_rect(picture: &mut Picture, columns: Range<i64>, rows: Range<i64>, colour: [u8; 3]) {
    let (width, height) = (i64::from(picture.width), i64::from(picture.height));
    for row in rows.start.max(0)..rows.end.min(height) {
        for column in columns.start.max(0)..columns.end.min(width) {
            let at = ((row * width + column) * 4) as usize;
            picture.rgba[at..at + 3].copy_from_slice(&colour);
        }
    }
}

/// An edge one pixel wide in `colour` just inside `picture`'s rounded outline, smoothed as
/// oso-render smooths a panel's.
fn outline(picture: &mut Picture, colour: [u8; 3]) {
    let (width, height) = (picture.width as f32, picture.height as f32);
    let radius = picture.radius as f32;
    // How much of a pixel the rounded shape `inset` pixels in from the outline covers.
    let covered = |x: f32, y: f32, inset: f32| {
        let (half_width, half_height) = (width / 2.0 - inset, height / 2.0 - inset);
        let corner = (radius - inset).max(0.0);
        let qx = (x - width / 2.0).abs() - (half_width - corner);
        let qy = (y - height / 2.0).abs() - (half_height - corner);
        let outside = qx.max(0.0).hypot(qy.max(0.0));
        let distance = outside + qx.max(qy).min(0.0) - corner;
        (0.5 - distance).clamp(0.0, 1.0)
    };
    for row in 0..picture.height {
        for column in 0..picture.width {
            let (x, y) = (column as f32 + 0.5, row as f32 + 0.5);
            let band = covered(x, y, 0.0) - covered(x, y, 1.0);
            if band <= 0.0 {
                continue;
            }
            let cover = (band * 255.0).round() as u8;
            let at = ((row * picture.width + column) * 4) as usize;
            for (channel, ink) in picture.rgba[at..at + 3].iter_mut().zip(colour) {
                *channel = over(ink, cover, *channel);
            }
        }
    }
}

/// Puts `bitmap` into `picture`, in the columns of `clip`, with its top left at `at`, a coverage glyph in `colour`;
/// what falls outside is left out.
fn put(
    picture: &mut Picture,
    bitmap: &oso_platform::text::GlyphBitmap,
    (x, y): (i64, i64),
    clip: &Range<i64>,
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
            if !clip.contains(&to_column) || to_column < 0 || to_column >= i64::from(picture.width)
            {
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

    use super::{Line, Run, over, paint, paint_line, paint_panel};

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
                above: 0.0,
                below: 0.0,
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

    #[test]
    fn a_toasts_panel_has_its_edge_inside_its_outline_and_its_rows_a_cell_in() {
        const EDGE: [u8; 3] = [250, 0, 0];
        let rows = [
            vec![Run {
                text: "ab",
                colour: INK,
            }],
            vec![Run {
                text: "c",
                colour: INK,
            }],
        ];
        let picture = paint_panel(&mut Blocks, &rows, (FILL, EDGE), (80, 32)).unwrap();
        assert_eq!((picture.width, picture.height, picture.radius), (80, 32, 8));
        // The edge along each side, past the corners' rounding, and the fill inside it.
        for (x, y) in [(40, 0), (40, 31), (0, 16), (79, 16)] {
            assert_eq!(pixel(&picture, x, y), [250, 0, 0, 255], "at {x}, {y}");
        }
        assert_eq!(pixel(&picture, 40, 1), [10, 20, 30, 255]);
        // A corner's pixel is outside the rounded outline: fill, as its layer cuts it.
        assert_eq!(pixel(&picture, 0, 0), [10, 20, 30, 255]);
        // Each row's first glyph a cell in, its top 4 over the row's baseline.
        assert_eq!(pixel(&picture, 8, 8), [200, 100, 50, 255]);
        assert_eq!(pixel(&picture, 8, 16 + 8), [200, 100, 50, 255]);
        // No room for a cell at each side: none.
        assert!(paint_panel(&mut Blocks, &rows, (FILL, EDGE), (16, 32)).is_none());
    }

    /// Over one page, a message's chip starts where the status chip ends, a quarter row below
    /// its toast's cells, and a tell at the bottom stays at its own (ADR 0323, section 1).
    #[test]
    fn a_message_s_chip_never_covers_the_status_chip() {
        use super::super::{Chip, Corner, Dressed, TellChip, pictures};
        use crate::text::Font;

        let wanted = |y: u32| Dressed {
            dim: None,
            chip: Some(Chip {
                corner: Corner::TopRight,
                runs: vec![("ab".to_owned(), INK)],
                fill: FILL,
                width: 400,
                font: Font::new(130, None, 1.0),
            }),
            tell: Some(TellChip {
                rect: [300, y, 80, 16],
                rows: vec![vec![("c".to_owned(), INK)]],
                fill: FILL,
                edge: INK,
                font: Font::new(130, None, 1.0),
            }),
            ask: None,
        };
        let tops = |y: u32| -> Vec<(u32, u32)> {
            (pictures(&mut Blocks, &wanted(y)).iter())
                .map(|(_, y, picture)| (*y, picture.height))
                .collect()
        };
        assert_eq!(
            tops(16),
            [(4, 16), (20, 16)],
            "a row down, under the status chip"
        );
        assert_eq!(tops(304), [(4, 16), (304, 16)], "the bottom's stays");
        // With no status chip, at its toast's cells.
        let alone = Dressed {
            chip: None,
            ..wanted(16)
        };
        assert_eq!(pictures(&mut Blocks, &alone)[0].1, 16);
    }

    /// The same words in a new size or line height are another chip to draw, a row of the new
    /// cells tall (ADR 0324).
    #[test]
    fn a_status_chip_follows_the_texts_size_and_line_height() {
        use oso_render::Face;

        use super::super::{Corner, status_chip};
        use crate::text::{Font, load};

        let spans = (
            Corner::TopRight,
            vec![("example.com".to_owned(), Face::Text)],
        );
        let chip = |font| status_chip(&spans, (FILL, &|_| INK), 1000, font);
        let mut drawn = Vec::new();
        for (size, line_height) in [(130, None), (150, Some(130)), (200, None)] {
            let font = Font::new(size, line_height, 2.0);
            assert!(chip(font) == chip(font));
            let mut system = load(font);
            let runs = [Run {
                text: "example.com",
                colour: INK,
            }];
            let picture = paint(&mut *system, &runs, FILL, 1000).unwrap();
            assert_eq!(picture.height, system.metrics().height as u32, "{size}");
            drawn.push((chip(font), picture.height));
        }
        assert!(drawn[0].0 != drawn[1].0 && drawn[1].0 != drawn[2].0);
        assert!(drawn[0].1 < drawn[1].1 && drawn[1].1 < drawn[2].1);
    }

    /// Each piece of an ask line at its own cell, its cursor's box with the text on it in the
    /// box's own colour, and a composition's lines at the row's foot (ADR 0323, section 4).
    #[test]
    fn an_ask_line_has_its_text_its_box_and_its_lines_at_their_cells() {
        const EDGE: [u8; 3] = [250, 0, 0];
        const KEY: [u8; 3] = [60, 60, 60];
        const BOX: [u8; 3] = [240, 240, 240];
        const ON: [u8; 3] = [1, 2, 3];
        let line = Line {
            fills: vec![(8..9, KEY)],
            texts: vec![(1, "ab".to_owned(), INK), (8, "c".to_owned(), INK)],
            caret: Some((2..3, ON, BOX)),
            composed: Some(((4..6, Some(5..6)), INK)),
        };
        let picture = paint_line(&mut Blocks, &line, (FILL, EDGE), (80, 16)).unwrap();
        assert_eq!((picture.width, picture.height, picture.radius), (80, 16, 8));
        let opaque = |[r, g, b]: [u8; 3]| [r, g, b, 255];
        assert_eq!(pixel(&picture, 8, 8), opaque(INK), "the first cell's glyph");
        assert_eq!(pixel(&picture, 12, 8), opaque(FILL));
        // The box over the second cell, and only it.
        assert_eq!(pixel(&picture, 16, 8), opaque(ON), "the glyph on the box");
        assert_eq!(pixel(&picture, 20, 8), opaque(BOX));
        assert_eq!(pixel(&picture, 24, 8), opaque(FILL));
        // A line a pixel thick under the composition, two under its segment.
        assert_eq!(pixel(&picture, 4 * 8, 15), opaque(INK));
        assert_eq!(pixel(&picture, 4 * 8, 14), opaque(FILL));
        assert_eq!(pixel(&picture, 5 * 8, 14), opaque(INK));
        // A key's fill inside the edge, its glyph on it.
        assert_eq!(pixel(&picture, 8 * 8 + 4, 8), opaque(KEY));
        assert_eq!(pixel(&picture, 8 * 8, 8), opaque(INK));
        assert_eq!(pixel(&picture, 8 * 8 + 4, 0), opaque(EDGE));
        assert!(paint_line(&mut Blocks, &line, (FILL, EDGE), (16, 16)).is_none());
    }
}
