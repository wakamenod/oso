//! Reads the PNG files `screenshot` writes, and the RGB ones the agent channel's `picture`
//! gives (ADR 0259), and tells what they show apart from the background (ADR 0049). Gives the
//! tiny PNG flows put on the clipboard (ADR 0142), with and without metadata (ADR 0264).
//!
//! Must not depend on: the app or the socket; it turns a file into pixels. It
//! reads what oso's encoder writes and refuses anything else.

use std::fs;
use std::path::Path;

const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// Bit depth 8, color type 6 (RGBA) or 2 (RGB), default compression and filter
/// methods, no interlace.
const IHDR_RGBA: [u8; 5] = [8, 6, 0, 0, 0];
const IHDR_RGB: [u8; 5] = [8, 2, 0, 0, 0];

/// A 1x1 RGBA PNG, for the clipboard's image: oso keeps it byte for byte.
pub const TINY: [u8; 70] = [
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0x64, 0x60, 0xF8, 0x5F,
    0x0F, 0x00, 0x02, 0x87, 0x01, 0x80, 0xEB, 0x47, 0xBA, 0x92, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// [`TINY`] with a `tEXt` comment, `Comment` = `CANARY-E2E`, after its header: oso keeps it
/// without the comment, as [`TINY`].
pub fn tiny_with_text() -> Vec<u8> {
    const TEXT: [u8; 30] = [
        0x00, 0x00, 0x00, 0x12, 0x74, 0x45, 0x58, 0x74, 0x43, 0x6F, 0x6D, 0x6D, 0x65, 0x6E, 0x74,
        0x00, 0x43, 0x41, 0x4E, 0x41, 0x52, 0x59, 0x2D, 0x45, 0x32, 0x45, 0xD6, 0xDA, 0x06, 0xF8,
    ];
    [&TINY[..33], &TEXT, &TINY[33..]].concat()
}

/// How far, in levels of 255, each channel of a picture oso draws may stray from the colour
/// in its file: [`near`] with this is what the picture flows count as the colour (ADR 0049).
/// Measured on 2026-12-11 on macOS with Metal: 0, every pixel of a solid picture, its edges
/// too, drawn at its own size (the BMP flows) or fitted (the PDF flow). Linux's lavapipe is
/// not measured yet, and 8 is the margin for it until a CI run measures it with
/// [`Png::stray`]. The tests below show that one level more is refused.
pub const PICTURE_LEVELS: u8 = 8;

/// Whether `pixel`'s red, green and blue are each within `levels` of `colour`'s. Its alpha
/// is not read.
pub fn near(pixel: &[u8], colour: [u8; 3], levels: u8) -> bool {
    pixel
        .iter()
        .zip(colour)
        .all(|(channel, wanted)| channel.abs_diff(wanted) <= levels)
        && pixel.len() >= 3
}

/// An image in 8-bit RGBA, rows top to bottom. An RGB file's pixels are opaque.
pub struct Png {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Where the topmost pixels that are not the background are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Foreground {
    pub pixels: usize,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

impl Png {
    /// Reads a file: its chunks in order, and every row of pixels.
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = fs::read(path).map_err(|e| format!("cannot read it: {e}"))?;
        Self::parse(&bytes)
    }

    /// Reads a file's bytes.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let mut rest = bytes
            .strip_prefix(&SIGNATURE)
            .ok_or("it has no PNG signature")?;
        let mut size = None;
        let mut channels = 4;
        let mut compressed = Vec::new();
        loop {
            let Chunk {
                kind,
                data,
                rest: after,
            } = next_chunk(rest)?;
            rest = after;
            match &kind {
                b"IHDR" => {
                    let (sides, tail) = data.split_at_checked(8).ok_or("a short IHDR")?;
                    channels = match tail {
                        tail if tail == IHDR_RGBA => 4,
                        tail if tail == IHDR_RGB => 3,
                        _ => return Err(format!("not 8-bit RGBA or RGB: {tail:?}")),
                    };
                    let side = |at: usize| {
                        u32::from_be_bytes([sides[at], sides[at + 1], sides[at + 2], sides[at + 3]])
                    };
                    size = Some((side(0), side(4)));
                }
                b"IDAT" => compressed.extend_from_slice(data),
                b"IEND" => break,
                other => return Err(format!("an unexpected chunk {other:?}")),
            }
        }
        let (width, height) = size.ok_or("no IHDR")?;
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&compressed)
            .map_err(|e| format!("cannot inflate it: {e:?}"))?;
        Ok(Self {
            width,
            height,
            rgba: unfilter(&raw, width, height, channels)?,
        })
    }

    /// How many pixels are `colour`, within [`PICTURE_LEVELS`].
    pub fn count(&self, colour: [u8; 3]) -> usize {
        self.rgba
            .chunks_exact(4)
            .filter(|pixel| near(pixel, colour, PICTURE_LEVELS))
            .count()
    }

    /// The most any channel strays from `colour` among the pixels within `loose` levels of it:
    /// what a tolerance for `colour` has to cover, to measure one. 0 if none is that close.
    pub fn stray(&self, colour: [u8; 3], loose: u8) -> u8 {
        self.rgba
            .chunks_exact(4)
            .filter(|pixel| near(pixel, colour, loose))
            .flat_map(|pixel| pixel.iter().zip(colour).map(|(at, want)| at.abs_diff(want)))
            .max()
            .unwrap_or(0)
    }

    /// How many pixels in `columns` of `rows` differ from the background, the bottom right
    /// corner's colour as for [`Png::foreground`].
    pub fn drawn_in(&self, columns: std::ops::Range<u32>, rows: std::ops::Range<u32>) -> usize {
        let Some(background) = self.rgba.last_chunk::<4>() else {
            return 0;
        };
        let stride = self.width as usize * 4;
        rows.filter(|&y| y < self.height)
            .flat_map(|y| {
                columns
                    .clone()
                    .filter(|&x| x < self.width)
                    .map(move |x| (x, y))
            })
            .filter(|&(x, y)| {
                let at = y as usize * stride + x as usize * 4;
                self.rgba.get(at..at + 4) != Some(&background[..])
            })
            .count()
    }

    /// How many pixels in `rows` differ from `other`'s, which has the same size.
    pub fn differs_in(&self, other: &Self, rows: std::ops::Range<u32>) -> usize {
        assert_eq!((self.width, self.height), (other.width, other.height));
        let stride = self.width as usize * 4;
        let (start, end) = (rows.start.min(self.height), rows.end.min(self.height));
        let bytes = start as usize * stride..end as usize * stride;
        let (a, b) = (&self.rgba[bytes.clone()], &other.rgba[bytes]);
        let pixels = a.chunks_exact(4).zip(b.chunks_exact(4));
        pixels.filter(|(a, b)| a != b).count()
    }

    /// What differs from the background in the topmost rows that hold any, down to
    /// the first row that holds none. So what lies below a gap of empty rows, such as the
    /// echo area under a window's card, does not count; a card's edge joins its window's
    /// rows, its header's among them (ADR 0298, ADR 0300). The background is taken to be the
    /// bottom right corner: nothing is drawn there unless the window is full to its last cell.
    pub fn foreground(&self) -> Option<Foreground> {
        self.foreground_in(0..self.width, 0..self.height)
    }

    /// As [`Self::foreground`], of the pixels in `columns` and `rows` only, as a window's cells
    /// inside its card's edge (ADR 0298). The background is still the whole picture's bottom
    /// right corner, and the box is in the whole picture's pixels.
    pub fn foreground_in(
        &self,
        columns: std::ops::Range<u32>,
        rows: std::ops::Range<u32>,
    ) -> Option<Foreground> {
        let background = self.rgba.last_chunk::<4>()?;
        let columns = columns.start.min(self.width)..columns.end.min(self.width);
        let rows = rows.start.min(self.height)..rows.end.min(self.height);
        let pixel = |x: u32, y: u32| {
            let at = (y as usize * self.width as usize + x as usize) * 4;
            &self.rgba[at..at + 4]
        };
        let drawn = |y: u32| columns.clone().any(|x| pixel(x, y) != background);
        let mut ys = rows.clone();
        let first = ys.by_ref().find(|&y| drawn(y))?;
        let end = ys.find(|&y| !drawn(y)).unwrap_or(rows.end);
        let mut found: Option<Foreground> = None;
        let drawn_pixels = (first..end).flat_map(|y| columns.clone().map(move |x| (x, y)));
        for (x, y) in drawn_pixels {
            if pixel(x, y) == background {
                continue;
            }
            found = Some(found.map_or(
                Foreground {
                    pixels: 1,
                    left: x,
                    top: y,
                    width: 1,
                    height: 1,
                },
                |seen| {
                    let left = seen.left.min(x);
                    let top = seen.top.min(y);
                    Foreground {
                        pixels: seen.pixels + 1,
                        left,
                        top,
                        width: (seen.left + seen.width).max(x + 1) - left,
                        height: (seen.top + seen.height).max(y + 1) - top,
                    }
                },
            ));
        }
        found
    }
}

/// One chunk of a file, and what follows it.
struct Chunk<'a> {
    kind: [u8; 4],
    data: &'a [u8],
    rest: &'a [u8],
}

/// The first chunk in `bytes`. The CRC is left to the encoder's own tests.
fn next_chunk(bytes: &[u8]) -> Result<Chunk<'_>, String> {
    let (length, rest) = bytes.split_first_chunk::<4>().ok_or("no more chunks")?;
    let length = u32::from_be_bytes(*length) as usize;
    let (kind, rest) = rest.split_first_chunk::<4>().ok_or("a cut-off chunk")?;
    let data = rest.get(..length).ok_or("a cut-off chunk")?;
    let rest = rest.get(length + 4..).ok_or("a cut-off chunk")?;
    Ok(Chunk {
        kind: *kind,
        data,
        rest,
    })
}

/// The pixels of `raw`, whose rows each start with their filter type. The
/// encoder only uses type 0, which leaves them as they are.
fn unfilter(raw: &[u8], width: u32, height: u32, channels: usize) -> Result<Vec<u8>, String> {
    let row = width as usize * channels;
    if width == 0 || height == 0 {
        return Err("an empty image".to_owned());
    }
    if raw.len() != (row + 1) * height as usize {
        return Err(format!(
            "{} bytes of pixels for {width} by {height}",
            raw.len()
        ));
    }
    let mut rgba = Vec::with_capacity(width as usize * 4 * height as usize);
    for line in raw.chunks_exact(row + 1) {
        let (filter, pixels) = line.split_first().ok_or("an empty row")?;
        if *filter != 0 {
            return Err(format!("a row with filter type {filter}"));
        }
        if channels == 4 {
            rgba.extend_from_slice(pixels);
        } else {
            for pixel in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
        }
    }
    Ok(rgba)
}

/// The helpers must see the smallest change they are meant to see, and refuse what they cannot
/// read, or a flow that passes proves nothing (ADR 0050). These need no window.
#[cfg(test)]
mod tests {
    use super::*;

    const BLACK: [u8; 4] = [0, 0, 0, 255];

    /// A `width` by `height` picture of `background`, with `pixels` set at `(x, y)`.
    fn picture(width: u32, height: u32, pixels: &[(u32, u32, [u8; 4])]) -> Png {
        let mut rgba = BLACK.repeat((width * height) as usize);
        for &(x, y, pixel) in pixels {
            let at = ((y * width + x) * 4) as usize;
            rgba[at..at + 4].copy_from_slice(&pixel);
        }
        Png {
            width,
            height,
            rgba,
        }
    }

    /// The bytes of a PNG file of `rows`, `channels` bytes a pixel, each row with filter type
    /// `filter`, as oso's encoder writes one (it writes type 0). The CRCs are left as zeros,
    /// which the reader does not check.
    fn encode(width: u32, rows: &[Vec<u8>], channels: u8, filter: u8) -> Vec<u8> {
        let chunk = |kind: &[u8; 4], data: &[u8]| {
            let length = u32::try_from(data.len()).unwrap().to_be_bytes();
            [&length[..], kind, data, &[0; 4]].concat()
        };
        let height = u32::try_from(rows.len()).unwrap();
        let colour_type = if channels == 4 { 6 } else { 2 };
        let header = [
            &width.to_be_bytes()[..],
            &height.to_be_bytes(),
            &[8, colour_type, 0, 0, 0],
        ]
        .concat();
        let raw: Vec<u8> = rows
            .iter()
            .flat_map(|row| std::iter::once(filter).chain(row.iter().copied()))
            .collect();
        let data = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
        [
            &SIGNATURE[..],
            &chunk(b"IHDR", &header),
            &chunk(b"IDAT", &data),
            &chunk(b"IEND", &[]),
        ]
        .concat()
    }

    #[test]
    fn near_takes_the_tolerance_and_refuses_one_level_more_in_any_channel() {
        let colour = [200, 100, 50];
        let level = PICTURE_LEVELS;
        assert!(near(
            &[200 + level, 100 - level, 50 + level, 0],
            colour,
            level
        ));
        for channel in 0..3 {
            let mut up = [200, 100, 50, 255];
            up[channel] += level + 1;
            assert!(!near(&up, colour, level), "channel {channel}, up");
            let mut down = [200, 100, 50, 255];
            down[channel] -= level + 1;
            assert!(!near(&down, colour, level), "channel {channel}, down");
        }
        assert!(!near(&[200, 100], colour, level), "a short pixel");
    }

    #[test]
    fn count_and_stray_see_a_pixel_one_level_past_the_tolerance() {
        let red = [200, 0, 0];
        let level = PICTURE_LEVELS;
        let shot = picture(
            4,
            1,
            &[
                (0, 0, [200, 0, 0, 255]),
                (1, 0, [200 - level, 0, 0, 255]),
                (2, 0, [200 - level - 1, 0, 0, 255]),
            ],
        );
        assert_eq!(shot.count(red), 2);
        assert_eq!(shot.stray(red, 32), level + 1);
        assert_eq!(shot.stray(red, level), level);
        assert_eq!(picture(2, 2, &[]).stray(red, 32), 0, "none near");
    }

    #[test]
    fn drawn_in_sees_one_pixel_one_level_off_and_only_where_it_looks() {
        // The bottom right corner is the background.
        let blank = picture(8, 4, &[]);
        assert_eq!(blank.drawn_in(0..8, 0..4), 0);
        let one = picture(8, 4, &[(3, 1, [0, 0, 1, 255])]);
        assert_eq!(one.drawn_in(0..8, 0..4), 1);
        assert_eq!(one.drawn_in(4..8, 0..4), 0, "left of its columns");
        assert_eq!(one.drawn_in(0..8, 2..4), 0, "above its rows");
        assert_eq!(
            one.drawn_in(0..100, 0..100),
            1,
            "ranges past the edges are cut"
        );
    }

    #[test]
    fn differs_in_sees_one_channel_one_level_off_in_its_rows() {
        let before = picture(8, 4, &[]);
        assert_eq!(before.differs_in(&picture(8, 4, &[]), 0..4), 0);
        for channel in 0..4 {
            let mut pixel = BLACK;
            pixel[channel] ^= 1;
            let after = picture(8, 4, &[(5, 2, pixel)]);
            assert_eq!(after.differs_in(&before, 0..4), 1, "channel {channel}");
            assert_eq!(after.differs_in(&before, 0..2), 0, "outside its rows");
        }
    }

    #[test]
    fn foreground_holds_the_top_rows_and_stops_at_an_empty_one() {
        assert_eq!(picture(8, 6, &[]).foreground(), None);
        let grey = [9, 9, 9, 255];
        let text = picture(8, 6, &[(2, 1, grey), (5, 2, grey), (1, 5, grey)]);
        // The pixel below the empty rows, as a modeline would be, is left out.
        assert_eq!(
            text.foreground(),
            Some(Foreground {
                pixels: 2,
                left: 2,
                top: 1,
                width: 4,
                height: 2,
            })
        );
        let one_more = picture(
            8,
            6,
            &[(2, 1, grey), (5, 2, grey), (6, 2, grey), (1, 5, grey)],
        );
        assert_eq!(one_more.foreground().map(|found| found.pixels), Some(3));
    }

    #[test]
    fn a_file_reads_back_as_written_in_rgba_and_rgb() {
        let rgba = vec![
            vec![1, 2, 3, 4, 5, 6, 7, 8],
            vec![9, 10, 11, 12, 13, 14, 15, 16],
        ];
        let png = Png::parse(&encode(2, &rgba, 4, 0)).unwrap();
        assert_eq!((png.width, png.height), (2, 2));
        assert_eq!(png.rgba, rgba.concat());
        let rgb = vec![vec![1, 2, 3, 4, 5, 6]];
        let png = Png::parse(&encode(2, &rgb, 3, 0)).unwrap();
        assert_eq!(png.rgba, [1, 2, 3, 255, 4, 5, 6, 255]);
    }

    #[test]
    fn what_the_reader_cannot_read_is_refused() {
        let rows = vec![vec![1, 2, 3, 4]];
        let good = encode(1, &rows, 4, 0);
        assert!(Png::parse(&good).is_ok(), "the file the others change");
        assert_eq!(
            Png::parse(&encode(1, &rows, 4, 1)).err().as_deref(),
            Some("a row with filter type 1"),
        );
        assert!(
            Png::parse(&encode(2, &rows, 4, 0)).is_err(),
            "too few pixels"
        );
        assert!(Png::parse(&good[..good.len() - 6]).is_err(), "cut off");
        assert!(Png::parse(&good[1..]).is_err(), "no signature");
        let mut sixteen_bits = good.clone();
        sixteen_bits[24] = 16;
        assert!(Png::parse(&sixteen_bits).is_err(), "16 bits a channel");
        // A text chunk after the header, which oso's encoder never writes.
        let text = [&[0, 0, 0, 1][..], b"tEXt", b"x", &[0; 4]].concat();
        let with_text = [&good[..33], &text, &good[33..]].concat();
        assert!(
            Png::parse(&with_text).is_err(),
            "a chunk oso does not write"
        );
    }
}
