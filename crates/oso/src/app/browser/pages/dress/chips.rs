//! The pictures of the chips over a web page (ADR 0313, ADR 0323): rows of text in the
//! theme's faces on a fill, shaped and rasterized by oso's own text system, Core Text in oso's
//! font, then made the RGBA the window layer shows over the page's view.
//!
//! Must not depend on: the browser, CEF or the window layer; it makes pixels and nothing else.
//!
//! - A chip has a cell's width of fill at each end, or a message's box its own room (ADR 0301, as
//!   amended), and its corners are rounded by half a row.
//! - Each glyph is in the cells of its cluster, as on oso's grid (`cells`), so a row takes the
//!   cells its panel has for it, whatever the font's advance is in pixels.
//! - The ask line's chip places each piece of its text at its own cell, so that its cursor's box
//!   and its composition's underlines are where the input method is told they are (ADR 0323).
//! - A coverage glyph is blended over the fill in sRGB, as the renderer blends text; a colour
//!   glyph, as an emoji, is put over it as it is.

use std::ops::Range;

use oso_platform::text::{CellMetrics, FontStyle, GlyphFormat, TextSystem};

mod cells;

/// A run of a chip's text, in one colour, sRGB bytes, and one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Run<'a> {
    pub(super) text: &'a str,
    pub(super) colour: [u8; 3],
    pub(super) style: FontStyle,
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

/// How a panel is laid out, in pixels: where its text starts, with as much room at its right, and
/// its corners' radius.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Look {
    pub(super) inside: [u32; 2],
    pub(super) radius: u32,
}

impl Look {
    /// On cells of `metrics`: a cell of room at each end, and corners rounded by half a row.
    pub(super) fn on_cells(metrics: CellMetrics) -> Self {
        Self {
            inside: [whole(metrics.width), 0],
            radius: whole(metrics.height).max(1) / 2,
        }
    }
}

/// A toast's panel over a page (ADR 0323): `size`, its width and height in pixels, of `fill`,
/// with an edge one pixel wide in `edge` just inside it, its corners rounded as a float's
/// are (ADR 0299), and `rows` of runs by `system`, a row each, where `look` says. What does
/// not fit its width is left out. `None` when it has no room for a cell.
pub(super) fn paint_panel(
    system: &mut dyn TextSystem,
    rows: &[Vec<Run<'_>>],
    (fill, edge): ([u8; 3], [u8; 3]),
    (width, height): (u32, u32),
    look: Look,
) -> Option<Picture> {
    let metrics = system.metrics();
    let ([pad, down], radius) = (look.inside, look.radius);
    let row_height = whole(metrics.height).max(1);
    let (width, height) = (width.min(MOST_WIDTH), height.min(MOST_WIDTH));
    if width <= 2 * pad || height == 0 {
        return None;
    }
    let mut picture = Picture {
        width,
        height,
        radius,
        rgba: [fill[0], fill[1], fill[2], 255].repeat((width * height) as usize),
    };
    outline(&mut picture, edge);
    let room = ((width - 2 * pad) as f32 / metrics.width.max(1.0)) as usize;
    let mut glyphs = Vec::new();
    for (index, runs) in rows.iter().enumerate() {
        let baseline = metrics.ascent + (down + index as u32 * row_height) as f32;
        let mut column = 0;
        for run in runs.iter().filter(|run| !run.text.is_empty()) {
            column = cells::place(system, (run.text, run.style), column, &mut glyphs);
            for glyph in glyphs.iter().filter(|glyph| glyph.cells.end <= room) {
                let Some(bitmap) = system.rasterize(glyph.key) else {
                    continue;
                };
                let left = pad as f32 + glyph.x;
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
    /// Its text, each piece at the cell it starts at, a key to press in bold (ADR 0354).
    pub(super) texts: Vec<(usize, String, [u8; 3], FontStyle)>,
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
    let metrics = system.metrics();
    let mut picture = paint_panel(system, &[], colours, size, Look::on_cells(metrics))?;
    let (width, height) = (i64::from(picture.width), i64::from(picture.height));
    let pixel = |column: usize| (column as f32 * metrics.width).round() as i64;
    let pixels = |cells: &Range<usize>| pixel(cells.start)..pixel(cells.end);
    for (cells, colour) in &line.fills {
        // Inside the edge, which stays whole.
        fill_rect(&mut picture, pixels(cells), 1..height - 1, *colour);
    }
    let mut glyphs = Vec::new();
    let mut texts = |picture: &mut Picture, clip: &Range<i64>, over: Option<[u8; 3]>| {
        for (column, text, colour, style) in &line.texts {
            cells::place(system, (text, *style), *column, &mut glyphs);
            for glyph in &glyphs {
                let Some(bitmap) = system.rasterize(glyph.key) else {
                    continue;
                };
                let x = glyph.x.round() as i64 + i64::from(bitmap.left);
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

    use super::{Line, Look, Run, over, paint_line, paint_panel};

    /// Cells 8 x 16, ascent 12; each character a glyph 8 wide, a 2 x 2 block of full coverage
    /// at its pen, its top 4 over the baseline, but a space, which draws nothing.
    struct Blocks;

    fn look() -> Look {
        Look::on_cells(Blocks.metrics())
    }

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

        fn shape(&mut self, text: &str, style: FontStyle, out: &mut Vec<ShapedGlyph>) {
            out.clear();
            for (at, (cluster, c)) in text.char_indices().enumerate() {
                out.push(ShapedGlyph {
                    key: GlyphKey {
                        font: FontId(0),
                        glyph: GlyphId(match c {
                            ' ' => 0,
                            'w' => 2,
                            _ if style == FontStyle::Bold => 3,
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
                // In bold, a block twice as wide.
                3 => Some(GlyphBitmap {
                    width: 4,
                    height: 2,
                    left: 0,
                    top: 4,
                    format: GlyphFormat::Coverage,
                    data: vec![255; 8],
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
                style: FontStyle::Regular,
            }],
            vec![Run {
                text: "c",
                colour: INK,
                style: FontStyle::Bold,
            }],
        ];
        let picture = paint_panel(&mut Blocks, &rows, (FILL, EDGE), (80, 32), look()).unwrap();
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
        assert!(paint_panel(&mut Blocks, &rows, (FILL, EDGE), (16, 32), look()).is_none());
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
            texts: vec![
                (1, "ab".to_owned(), INK, FontStyle::Regular),
                (8, "c".to_owned(), INK, FontStyle::Bold),
            ],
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
        // A key's fill inside the edge, its glyph on it, in bold.
        assert_eq!(pixel(&picture, 8 * 8 + 3, 8), opaque(INK));
        assert_eq!(pixel(&picture, 8 * 8 + 4, 8), opaque(KEY));
        assert_eq!(pixel(&picture, 8 * 8, 8), opaque(INK));
        assert_eq!(pixel(&picture, 8 * 8 + 4, 0), opaque(EDGE));
        assert!(paint_line(&mut Blocks, &line, (FILL, EDGE), (16, 16)).is_none());
    }

    /// The pixels of row `row`'s cell `cell` in `picture`, its text in `inside` with cells
    /// `width` x `height`, that are not the fill.
    fn inked(
        picture: &super::Picture,
        inside: u32,
        [width, height]: [u32; 2],
        at: [u32; 2],
    ) -> usize {
        let [row, cell] = at;
        let (left, top) = (inside + cell * width, inside + row * height);
        (top..top + height)
            .flat_map(|y| (left..left + width).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(picture, x, y)[..3] != FILL)
            .count()
    }

    /// Every letter of a message is in its own cell and none is left out, at any font size and
    /// scale, though the font's advance is not a whole number of pixels: in Latin, in Japanese, and
    /// after an error's mark (ADR 0301, ADR 0323).
    #[test]
    fn a_messages_letters_are_all_drawn_in_their_cells_at_any_size_and_scale() {
        const INSIDE: u32 = 12;
        let latin = "Apageopenedfromtextwithheldfromagentsisnotbookmarked";
        let japanese = "\u{3042}\u{6f22}".repeat(13);
        let mut lost = Vec::new();
        for tenths in (80..=240).step_by(5) {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let font = crate::text::Font::new(None, tenths, None, scale);
                let (base, mut scaled, _) = crate::text::load_both(&font);
                let metrics = scaled.metrics();
                let cell = [metrics.width as u32, metrics.height as u32];
                let run = |text, style| Run {
                    text,
                    colour: INK,
                    style,
                };
                let rows = [
                    vec![run(latin, FontStyle::Regular)],
                    vec![run(&japanese, FontStyle::Regular)],
                    vec![
                        run("✕ ", FontStyle::Regular),
                        run(&latin[2..], FontStyle::Regular),
                    ],
                ];
                let size = (
                    52 * cell[0] + 2 * INSIDE,
                    rows.len() as u32 * cell[1] + 2 * INSIDE,
                );
                let look = Look {
                    inside: [INSIDE; 2],
                    ..Look::on_cells(base.metrics())
                };
                let picture = paint_panel(&mut *scaled, &rows, (FILL, FILL), size, look).unwrap();
                for row in 0..3 {
                    // The space after the mark draws nothing.
                    for at in (0..52).filter(|&at| (row, at) != (2, 1)) {
                        if inked(&picture, INSIDE, cell, [row, at]) == 0 {
                            lost.push((tenths, scale, row, at));
                        }
                    }
                }
            }
        }
        assert!(lost.is_empty(), "{} cells empty: {lost:?}", lost.len());
    }

    /// A long answer's letters stay in the cells its cursor's box is counted in.
    #[test]
    fn an_ask_lines_letters_are_all_in_their_cells_at_any_size_and_scale() {
        for tenths in (80..=240).step_by(5) {
            for scale in [1.0, 1.25, 1.5, 2.0] {
                let font = crate::text::Font::new(None, tenths, None, scale);
                let (mut base, _, _) = crate::text::load_both(&font);
                let metrics = base.metrics();
                let cell = [metrics.width as u32, metrics.height as u32];
                let line = Line {
                    fills: Vec::new(),
                    texts: vec![(0, "n".repeat(60) + " n", INK, FontStyle::Regular)],
                    caret: None,
                    composed: None,
                };
                let size = (64 * cell[0], cell[1]);
                let picture = paint_line(&mut *base, &line, (FILL, FILL), size).unwrap();
                let empty: Vec<u32> = (0..64)
                    .filter(|&at| inked(&picture, 0, cell, [0, at]) == 0)
                    .collect();
                assert_eq!(empty, [60, 62, 63], "{tenths} tenths at {scale}");
            }
        }
    }
}
