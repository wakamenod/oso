//! Turning a picture, and a point of it back (ADR 0357, steps 2 and 3). A simulator's surface
//! stays upright when its device is turned, and the app on it lies on its side: the helper turns
//! it back, so that oso gets the picture as a person sees it, with the size that goes with it.
//!
//! Must not depend on: where the pixels come from, or which number of Apple's means which turn.

/// Bytes a pixel.
const PIXEL: usize = 4;

/// Pixels a side of the squares that are turned one by one, so that the rows they read and write
/// stay in the processor's cache.
const SQUARE: usize = 32;

/// Rows start at whole lines of the processor's cache, as in a surface.
const LINE: usize = 64;

/// What has to be done with the surface's picture to see it upright.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    None,
    /// A quarter with the clock.
    Right,
    Half,
    /// A quarter against the clock.
    Left,
}

/// How a picture's pixels lie: its width and height, and the bytes from a row to the next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    pub width: usize,
    pub height: usize,
    pub stride: usize,
}

impl Turn {
    /// The shape that a picture of `shape` has after it.
    #[must_use]
    pub fn of(self, shape: Shape) -> Shape {
        match self {
            Self::None | Self::Half => shape,
            Self::Left | Self::Right => Shape {
                width: shape.height,
                height: shape.width,
                stride: (shape.height * PIXEL).next_multiple_of(LINE),
            },
        }
    }

    /// Where a point of the turned picture is on the surface: how far from its left and its top,
    /// from 0 to 1, as `x` and `y` are.
    #[must_use]
    pub fn back(self, (x, y): (f64, f64)) -> (f64, f64) {
        match self {
            Self::None => (x, y),
            Self::Right => (y, 1.0 - x),
            Self::Half => (1.0 - x, 1.0 - y),
            Self::Left => (1.0 - y, x),
        }
    }

    /// Writes `from`, a picture of `shape`, turned into `out`, one of [`Self::of`] it. `None`, with
    /// anything in `out`, if either has fewer bytes than its shape.
    pub fn copy(self, from: &[u8], shape: Shape, out: &mut [u8]) -> Option<()> {
        let to = self.of(shape);
        let from = from.get(..shape.stride * shape.height)?;
        let out = out.get_mut(..to.stride * to.height)?;
        if self == Self::None {
            out.copy_from_slice(from);
            return Some(());
        }
        if shape.width * PIXEL > shape.stride || shape.width == 0 {
            return None;
        }
        for (band, rows) in out.chunks_mut(to.stride * SQUARE).enumerate() {
            for left in (0..to.width).step_by(SQUARE) {
                let columns = left..(left + SQUARE).min(to.width);
                for (y, row) in rows.chunks_exact_mut(to.stride).enumerate() {
                    let y = band * SQUARE + y;
                    let row = &mut row[columns.start * PIXEL..columns.end * PIXEL];
                    for (x, pixel) in columns.clone().zip(row.chunks_exact_mut(PIXEL)) {
                        // Where this pixel is in `from`.
                        let (x, y) = match self {
                            Self::None => (x, y),
                            Self::Right => (y, shape.height - 1 - x),
                            Self::Half => (shape.width - 1 - x, shape.height - 1 - y),
                            Self::Left => (shape.width - 1 - y, x),
                        };
                        let at = y * shape.stride + x * PIXEL;
                        pixel.copy_from_slice(&from[at..at + PIXEL]);
                    }
                }
            }
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::{LINE, PIXEL, SQUARE, Shape, Turn};

    /// Pixels that say where they are, larger than a square and of no whole number of them.
    fn picture() -> (Vec<u8>, Shape) {
        let (width, height) = (SQUARE + 5, 2 * SQUARE + 3);
        let stride = (width * PIXEL).next_multiple_of(LINE);
        let mut bytes = vec![0; stride * height];
        for y in 0..height {
            for x in 0..width {
                let at = y * stride + x * PIXEL;
                let (x, y) = (u8::try_from(x).unwrap(), u8::try_from(y).unwrap());
                bytes[at..at + PIXEL].copy_from_slice(&[x, y, 7, 255]);
            }
        }
        let shape = Shape {
            width,
            height,
            stride,
        };
        (bytes, shape)
    }

    fn turned(turn: Turn, from: &[u8], shape: Shape) -> (Vec<u8>, Shape) {
        let to = turn.of(shape);
        let mut out = vec![0; to.stride * to.height];
        turn.copy(from, shape, &mut out).unwrap();
        (out, to)
    }

    fn at(bytes: &[u8], shape: Shape, x: usize, y: usize) -> (usize, usize) {
        let at = y * shape.stride + x * PIXEL;
        (bytes[at].into(), bytes[at + 1].into())
    }

    #[test]
    fn each_corner_goes_where_the_turn_brings_it() {
        let (bytes, shape) = picture();
        let (right, bottom) = (shape.width - 1, shape.height - 1);
        for (turn, first, last_of_row) in [
            (Turn::None, (0, 0), (right, 0)),
            (Turn::Right, (0, bottom), (0, 0)),
            (Turn::Half, (right, bottom), (0, bottom)),
            (Turn::Left, (right, 0), (right, bottom)),
        ] {
            let (out, to) = turned(turn, &bytes, shape);
            assert_eq!(at(&out, to, 0, 0), first, "{turn:?}");
            assert_eq!(at(&out, to, to.width - 1, 0), last_of_row, "{turn:?}");
        }
    }

    #[test]
    fn a_point_goes_back_to_the_pixel_that_is_seen_there() {
        let (bytes, shape) = picture();
        // The middle of a pixel, as a part of its side.
        let part = |at: usize, side: usize| (at as f64 + 0.5) / side as f64;
        for turn in [Turn::None, Turn::Right, Turn::Half, Turn::Left] {
            let (out, to) = turned(turn, &bytes, shape);
            for (x, y) in [(0, 0), (3, 10), (to.width - 1, 1), (2, to.height - 1)] {
                let (left, top) = turn.back((part(x, to.width), part(y, to.height)));
                let (seen_x, seen_y) = at(&out, to, x, y);
                let near = |part: f64, at: usize, side: usize| {
                    (part * side as f64 - (at as f64 + 0.5)).abs() < 1e-6
                };
                assert!(near(left, seen_x, shape.width), "{turn:?} {x} {y}");
                assert!(near(top, seen_y, shape.height), "{turn:?} {x} {y}");
            }
        }
    }

    #[test]
    fn a_turn_and_its_opposite_give_the_picture_back() {
        let (bytes, shape) = picture();
        for (there, back) in [
            (Turn::Right, Turn::Left),
            (Turn::Left, Turn::Right),
            (Turn::Half, Turn::Half),
        ] {
            let (out, to) = turned(there, &bytes, shape);
            assert_eq!(turned(back, &out, to), (bytes.clone(), shape), "{there:?}");
        }
    }

    #[test]
    fn too_few_bytes_are_refused() {
        let (bytes, shape) = picture();
        let mut out = vec![0; bytes.len() * 2];
        for turn in [Turn::None, Turn::Left] {
            assert_eq!(turn.copy(&bytes[1..], shape, &mut out), None);
            assert_eq!(turn.copy(&bytes, shape, &mut [0; 8]), None);
        }
    }
}
