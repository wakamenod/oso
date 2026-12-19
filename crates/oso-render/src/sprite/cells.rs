//! Box drawing and block elements (U+2500 to U+259F) as shapes the size of their cell, in place
//! of the font's glyphs, so that lines and blocks of neighbouring cells meet at any row height:
//! a font draws them for its own line, and a taller row would leave a gap at each.
//!
//! Must not depend on: anything else in this crate; it knows characters, a cell's metrics and
//! pixels.
//!
//! - Straight lines and blocks are whole pixels, with no smoothing. Only arcs, diagonals and
//!   shades have partial coverage.
//! - A line is as thick as oso's own thin lines, a heavy one twice that, and a double one is two
//!   lines with one line's width between them. Each is where its neighbours' is: on the cell's
//!   middle, to the pixel, at any size.
//! - Bold and italic change nothing: the characters have weights of their own.

use oso_platform::text::{CellMetrics, GlyphBitmap, GlyphFormat};
use tiny_skia::{LineCap, Paint, PathBuilder, PixmapMut, Stroke, Transform};

/// A character drawn as a shape the size of its cell: its place from U+2500.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CellShape(u8);

/// The first and the last character drawn as a shape.
const FIRST: u32 = 0x2500;
const LAST: u32 = 0x259F;

impl CellShape {
    /// The shape `c` draws as, if it is box drawing or a block element.
    pub(crate) fn of(c: char) -> Option<Self> {
        let place = u32::from(c).checked_sub(FIRST)?;
        (place <= LAST - FIRST)
            .then(|| u8::try_from(place).ok())
            .flatten()
            .map(Self)
    }

    /// Its bitmap, the size of one cell of `metrics` and over it, its thin lines as thick as the
    /// scene's: a point, the cell's height over 16, in whole pixels. `None` for cells too small to
    /// draw in.
    pub(crate) fn bitmap(self, metrics: CellMetrics) -> Option<GlyphBitmap> {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a cell's side is a few hundred whole pixels at most, and the cast saturates"
        )]
        let pixels = |side: f32| side as u32;
        let (width, height) = (pixels(metrics.width), pixels(metrics.height));
        let line = pixels((metrics.height / 16.0).round());
        Some(GlyphBitmap {
            width,
            height,
            left: 0,
            top: i32::try_from(pixels(metrics.ascent)).ok()?,
            format: GlyphFormat::Coverage,
            data: self.coverage([width, height], line)?,
        })
    }

    /// Its coverage in a cell `width` x `height` pixels, a byte a pixel, row by row from the top,
    /// with thin lines `line` pixels thick. `None` for a cell with no pixel.
    fn coverage(self, [width, height]: [u32; 2], line: u32) -> Option<Vec<u8>> {
        let mut canvas = Canvas::new(width, height, line.max(1))?;
        match (self.0, arms_at(self.0)) {
            (_, Some(arms)) => canvas.arms(arms),
            (place @ 0x00..=0x7F, None) => canvas.unarmed(place)?,
            (place, None) => canvas.block(place),
        }
        Some(canvas.data)
    }
}

/// What goes from a cell's middle to one of its sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Arm {
    None,
    Light,
    Heavy,
    Double,
}

/// A box character's arms: up, right, down and left.
type Arms = [Arm; 4];

/// The arms of U+2500 to U+257F, a digit each: up, right, down and left; 1 is light, 2 heavy
/// and 3 double. None for a dashed line, an arc or a diagonal.
#[rustfmt::skip]
const ARMS: [u16; 0x80] = [
    // U+2500
    0x0101, 0x0202, 0x1010, 0x2020, 0x0000, 0x0000, 0x0000, 0x0000,
    0x0000, 0x0000, 0x0000, 0x0000, 0x0110, 0x0210, 0x0120, 0x0220,
    // U+2510
    0x0011, 0x0012, 0x0021, 0x0022, 0x1100, 0x1200, 0x2100, 0x2200,
    0x1001, 0x1002, 0x2001, 0x2002, 0x1110, 0x1210, 0x2110, 0x1120,
    // U+2520
    0x2120, 0x2210, 0x1220, 0x2220, 0x1011, 0x1012, 0x2011, 0x1021,
    0x2021, 0x2012, 0x1022, 0x2022, 0x0111, 0x0112, 0x0211, 0x0212,
    // U+2530
    0x0121, 0x0122, 0x0221, 0x0222, 0x1101, 0x1102, 0x1201, 0x1202,
    0x2101, 0x2102, 0x2201, 0x2202, 0x1111, 0x1112, 0x1211, 0x1212,
    // U+2540
    0x2111, 0x1121, 0x2121, 0x2112, 0x2211, 0x1122, 0x1221, 0x2212,
    0x1222, 0x2122, 0x2221, 0x2222, 0x0000, 0x0000, 0x0000, 0x0000,
    // U+2550
    0x0303, 0x3030, 0x0310, 0x0130, 0x0330, 0x0013, 0x0031, 0x0033,
    0x1300, 0x3100, 0x3300, 0x1003, 0x3001, 0x3003, 0x1310, 0x3130,
    // U+2560
    0x3330, 0x1013, 0x3031, 0x3033, 0x0313, 0x0131, 0x0333, 0x1303,
    0x3101, 0x3303, 0x1313, 0x3131, 0x3333, 0x0000, 0x0000, 0x0000,
    // U+2570
    0x0000, 0x0000, 0x0000, 0x0000, 0x0001, 0x1000, 0x0100, 0x0010,
    0x0002, 0x2000, 0x0200, 0x0020, 0x0201, 0x1020, 0x0102, 0x2010,
];

/// The arms of the box character at `place` from U+2500, if it has any.
fn arms_at(place: u8) -> Option<Arms> {
    let digits = *ARMS
        .get(usize::from(place))
        .filter(|digits| **digits != 0)?;
    Some([12, 8, 4, 0].map(|shift| match (digits >> shift) & 0xF {
        0 => Arm::None,
        1 => Arm::Light,
        2 => Arm::Heavy,
        _ => Arm::Double,
    }))
}

/// Which way a line goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Across,
    Down,
}

/// A cell being drawn.
struct Canvas {
    width: i32,
    height: i32,
    /// A thin line's thickness.
    line: i32,
    data: Vec<u8>,
}

impl Canvas {
    fn new(width: u32, height: u32, line: u32) -> Option<Self> {
        let pixels = usize::try_from(width.checked_mul(height)?).ok()?;
        let side = |side: u32| i32::try_from(side).ok().filter(|side| *side > 0);
        Some(Self {
            width: side(width)?,
            height: side(height)?,
            line: i32::try_from(line).ok()?,
            data: vec![0; pixels],
        })
    }

    /// Sets the pixels from `x` to `right` and from `y` to `bottom`, where the cell has them.
    fn fill(&mut self, [x, right]: [i32; 2], [y, bottom]: [i32; 2], coverage: u8) {
        let (x, right) = (x.clamp(0, self.width), right.clamp(0, self.width));
        for row in y.clamp(0, self.height)..bottom.clamp(0, self.height) {
            let at = |column: i32| (row * self.width + column) as usize;
            if x < right {
                self.data[at(x)..at(right)].fill(coverage);
            }
        }
    }

    /// [`Canvas::fill`] of `along` a line that goes `way`, and `across` it.
    fn fill_way(&mut self, way: Way, along: [i32; 2], across: [i32; 2], coverage: u8) {
        match way {
            Way::Across => self.fill(along, across, coverage),
            Way::Down => self.fill(across, along, coverage),
        }
    }

    /// The cell's length along a line that goes `way`.
    fn length(&self, way: Way) -> i32 {
        match way {
            Way::Across => self.width,
            Way::Down => self.height,
        }
    }

    /// From where to where, across itself, a line of `arm` that goes `way` is, on the cell's
    /// middle. A font's horizontal line is a little under the middle, so an odd pixel goes above.
    fn band(&self, way: Way, arm: Arm) -> [i32; 2] {
        let middle = |thick: i32| match way {
            Way::Across => (self.height - thick + 1).div_euclid(2),
            Way::Down => (self.width - thick).div_euclid(2),
        };
        match arm {
            Arm::None | Arm::Light => [middle(self.line), middle(self.line) + self.line],
            Arm::Heavy => [middle(2 * self.line), middle(2 * self.line) + 2 * self.line],
            // Around a light line's place, which is the space between its two.
            Arm::Double => {
                let light = middle(self.line);
                [light - self.line, light + 2 * self.line]
            }
        }
    }

    /// Draws a box character with `arms`: each arm's band, a double one's as one, from its side
    /// to the far edge of what it meets, so that corners are whole, then the space between each
    /// double one's lines.
    fn arms(&mut self, [up, right, down, left]: Arms) {
        let sides = [
            (Way::Down, up, down, [left, right], true),
            (Way::Down, down, up, [left, right], false),
            (Way::Across, left, right, [up, down], true),
            (Way::Across, right, left, [up, down], false),
        ];
        for (way, arm, _, met, from_start) in sides {
            if arm != Arm::None {
                let [near, far] = self.band(other(way), met[0].max(met[1]));
                let along = match from_start {
                    true => [0, far],
                    false => [near, self.length(way)],
                };
                let band = self.band(way, arm);
                self.fill_way(way, along, band, u8::MAX);
            }
        }
        for (way, arm, opposite, met, from_start) in sides {
            if arm != Arm::Double {
                continue;
            }
            let [near, far] = self.band(other(way), Arm::Light);
            // It goes on into another double line's space, and past a line that only leaves one
            // of the two, but stops at a line it ends on or that crosses both.
            let joined = met.contains(&Arm::Double)
                || (opposite == Arm::Double && met.contains(&Arm::None))
                || met == [Arm::None; 2];
            let along = match (from_start, joined) {
                (true, true) => [0, far],
                (true, false) => [0, near],
                (false, true) => [near, self.length(way)],
                (false, false) => [far, self.length(way)],
            };
            let space = self.band(way, Arm::Light);
            self.fill_way(way, along, space, 0);
        }
    }

    /// Draws the box character at `place` from U+2500 that has no arms.
    fn unarmed(&mut self, place: u8) -> Option<()> {
        let heavy = if place % 2 == 1 {
            Arm::Heavy
        } else {
            Arm::Light
        };
        let way = if place % 4 < 2 {
            Way::Across
        } else {
            Way::Down
        };
        match place {
            0x04..=0x07 => self.dashes(way, heavy, 3),
            0x08..=0x0B => self.dashes(way, heavy, 4),
            0x4C..=0x4F => self.dashes(way, heavy, 2),
            _ => return self.curve(place),
        }
        Some(())
    }

    /// Draws a line of `count` dashes from side to side, a line's thickness apart, and two
    /// dashes going down twice that, as fonts draw them: two cells' dashes meet.
    fn dashes(&mut self, way: Way, arm: Arm, count: i32) {
        let (band, length) = (self.band(way, arm), self.length(way));
        let space = match (way, count) {
            (Way::Down, 2) => 2 * self.line,
            _ => self.line,
        };
        let drawn = length - (count - 1) * space;
        for dash in 0..count {
            let start = dash * drawn / count + dash * space;
            let end = (dash + 1) * drawn / count + dash * space;
            self.fill_way(way, [start, end.max(start + 1)], band, u8::MAX);
        }
    }

    /// Draws an arc or a diagonal, a light line thick and smoothed.
    fn curve(&mut self, place: u8) -> Option<()> {
        let (width, height) = (self.width as f32, self.height as f32);
        let half = self.line as f32 / 2.0;
        // The middles of the straight lines an arc goes on as.
        let x = self.band(Way::Down, Arm::Light)[0] as f32 + half;
        let y = self.band(Way::Across, Arm::Light)[0] as f32 + half;
        let mut path = PathBuilder::new();
        let mut arc = |down: bool, right: bool| {
            let (end_x, end_y) = (
                if right { width } else { 0.0 },
                if down { height } else { 0.0 },
            );
            // Straight for its last line's thickness, so that it ends in whole pixels.
            let radius = ((end_x - x).abs().min((end_y - y).abs()) - 2.0 * half).max(0.0);
            let (to_x, to_y) = ((end_x - x).signum() * radius, (end_y - y).signum() * radius);
            // A quarter of a circle as a cubic.
            let pull = 1.0 - 0.552_284_8;
            path.move_to(x, end_y);
            path.line_to(x, y + to_y);
            path.cubic_to(x, y + pull * to_y, x + pull * to_x, y, x + to_x, y);
            path.line_to(end_x, y);
        };
        match place {
            0x6D => arc(true, true),
            0x6E => arc(true, false),
            0x6F => arc(false, false),
            0x70 => arc(false, true),
            _ => {
                if place != 0x72 {
                    path.move_to(width, 0.0);
                    path.line_to(0.0, height);
                }
                if place != 0x71 {
                    path.move_to(0.0, 0.0);
                    path.line_to(width, height);
                }
            }
        }
        // An arc ends at the cell's edge; a diagonal goes past it, so that it meets the next.
        let line_cap = if place < 0x71 {
            LineCap::Butt
        } else {
            LineCap::Square
        };
        let stroke = Stroke {
            width: self.line as f32,
            line_cap,
            ..Stroke::default()
        };
        let mut pixels = vec![0; self.data.len().checked_mul(4)?];
        let mut pixmap = PixmapMut::from_bytes(
            &mut pixels,
            u32::try_from(self.width).ok()?,
            u32::try_from(self.height).ok()?,
        )?;
        pixmap.stroke_path(
            &path.finish()?,
            &Paint::default(),
            &stroke,
            Transform::identity(),
            None,
        );
        for (pixel, rgba) in self.data.iter_mut().zip(pixels.chunks_exact(4)) {
            *pixel = rgba[3];
        }
        Some(())
    }

    /// Draws the block element at `place` from U+2500.
    fn block(&mut self, place: u8) {
        let (width, height) = (self.width, self.height);
        // Eighths in whole pixels, at least one, and half of a side as its other half leaves it.
        let eighths = |side: i32, n: i32| ((side * n + 4) / 8).clamp(1, side);
        let (left, top) = (eighths(width, 4), height - eighths(height, 4));
        let (all_x, all_y) = ([0, width], [0, height]);
        match place {
            0x80 => self.fill(all_x, [0, top], u8::MAX),
            0x81..=0x88 => {
                let tall = eighths(height, i32::from(place) - 0x80);
                self.fill(all_x, [height - tall, height], u8::MAX);
            }
            0x89..=0x8F => {
                let wide = eighths(width, 0x90 - i32::from(place));
                self.fill([0, wide], all_y, u8::MAX);
            }
            0x90 => self.fill([left, width], all_y, u8::MAX),
            0x91 => self.fill(all_x, all_y, 0x40),
            0x92 => self.fill(all_x, all_y, 0x80),
            0x93 => self.fill(all_x, all_y, 0xC0),
            0x94 => self.fill(all_x, [0, eighths(height, 1)], u8::MAX),
            0x95 => self.fill([width - eighths(width, 1), width], all_y, u8::MAX),
            _ => {
                // Which quarters: upper left, upper right, lower left and lower right.
                let quarters = match place {
                    0x96 => [false, false, true, false],
                    0x97 => [false, false, false, true],
                    0x98 => [true, false, false, false],
                    0x99 => [true, false, true, true],
                    0x9A => [true, false, false, true],
                    0x9B => [true, true, true, false],
                    0x9C => [true, true, false, true],
                    0x9D => [false, true, false, false],
                    0x9E => [false, true, true, false],
                    _ => [false, true, true, true],
                };
                let columns = [[0, left], [left, width]];
                let rows = [[0, top], [top, height]];
                for (quarter, _) in quarters.iter().enumerate().filter(|(_, drawn)| **drawn) {
                    self.fill(columns[quarter % 2], rows[quarter / 2], u8::MAX);
                }
            }
        }
    }
}

/// The way across `way`.
fn other(way: Way) -> Way {
    match way {
        Way::Across => Way::Down,
        Way::Down => Way::Across,
    }
}

#[cfg(test)]
mod tests;
