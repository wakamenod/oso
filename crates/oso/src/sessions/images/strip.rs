//! The metadata taken out of the clipboard's image before it is kept for a session (ADR 0264):
//! where, when and with what it was taken, names, comments and thumbnails.
//!
//! Must not depend on: a decoder, the disk or a thread. It walks the container, reading lengths
//! and markers and never pixel data, so that oso links no decoder (ADR 0231) and parses no
//! pixels of another app's.
//!
//! - What is kept is a list per format, and everything else is dropped: a part a new writer
//!   adds is never let through because nobody named it.
//! - The result is ranges of the input, in order, and a few small parts made anew (a header
//!   whose length changed, an EXIF holding the Orientation alone), so the image is written
//!   with no second copy of it.
//! - What the walk cannot follow, or a part it does not know and cannot leave out, is refused:
//!   nothing is ever kept as it came because it could not be read.
//! - An image with nothing to drop comes out byte for byte as it came.

use std::ops::Range;

use oso_platform::clipboard::ImageKind;

mod gif;
mod jpeg;
mod png;
mod webp;

/// Why an image was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Its bytes do not start as its type's do.
    NotKind,
    /// It ends early, or a length or marker in it is wrong.
    Damaged,
    /// It has a part that must be kept to show it and that this walk does not know.
    Unknown,
}

impl Refused {
    /// What the echo area says of an image of `kind` refused so.
    pub fn say(self, kind: ImageKind) -> String {
        let kind = match kind {
            ImageKind::Png => "PNG",
            ImageKind::Jpeg => "JPEG",
            ImageKind::Gif => "GIF",
            ImageKind::Webp => "WebP",
            ImageKind::Tiff => "TIFF",
        };
        match self {
            Self::NotKind => {
                format!(
                    "The clipboard's image is not the {kind} it claims to be; nothing is attached"
                )
            }
            Self::Damaged => format!("The clipboard's {kind} is damaged; nothing is attached"),
            Self::Unknown => format!(
                "The clipboard's {kind} has a part oso cannot check for metadata; nothing is attached"
            ),
        }
    }
}

/// An image with its metadata taken out: parts of the input and parts made anew, in order.
#[derive(Debug)]
pub struct Stripped<'a> {
    source: &'a [u8],
    parts: Vec<Part>,
}

/// One part of a [`Stripped`] image.
#[derive(Debug)]
enum Part {
    /// These bytes of the input.
    Kept(Range<usize>),
    /// Bytes made anew.
    Made(Vec<u8>),
}

impl<'a> Stripped<'a> {
    fn new(source: &'a [u8]) -> Self {
        Self {
            source,
            parts: Vec::new(),
        }
    }

    /// Keeps the input's bytes `range`, joined to the last part if it ends where `range` starts.
    fn keep(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        if let Some(Part::Kept(last)) = self.parts.last_mut()
            && last.end == range.start
        {
            last.end = range.end;
            return;
        }
        self.parts.push(Part::Kept(range));
    }

    fn make(&mut self, bytes: Vec<u8>) {
        self.parts.push(Part::Made(bytes));
    }

    /// The image's bytes, in pieces, in order.
    pub fn pieces(&self) -> impl Iterator<Item = &[u8]> {
        self.parts.iter().map(|part| match part {
            Part::Kept(range) => &self.source[range.clone()],
            Part::Made(bytes) => bytes.as_slice(),
        })
    }

    /// The image's bytes in one piece.
    #[cfg(test)]
    pub fn to_vec(&self) -> Vec<u8> {
        self.pieces().flatten().copied().collect()
    }
}

/// `bytes`, an image of `kind`, with its metadata taken out, or why it is refused. A TIFF is
/// refused: it is converted to PNG first, and the PNG is stripped.
pub fn strip(kind: ImageKind, bytes: &[u8]) -> Result<Stripped<'_>, Refused> {
    match kind {
        ImageKind::Png => png::strip(bytes),
        ImageKind::Jpeg => jpeg::strip(bytes),
        ImageKind::Gif => gif::strip(bytes),
        ImageKind::Webp => webp::strip(bytes),
        ImageKind::Tiff => Err(Refused::Unknown),
    }
}

/// The two bytes at `at`, big-endian.
fn be16(bytes: &[u8], at: usize) -> Result<usize, Refused> {
    match bytes.get(at..at.checked_add(2).ok_or(Refused::Damaged)?) {
        Some(&[a, b]) => Ok(usize::from(u16::from_be_bytes([a, b]))),
        _ => Err(Refused::Damaged),
    }
}

/// The four bytes at `at`, big-endian.
fn be32(bytes: &[u8], at: usize) -> Result<usize, Refused> {
    let four = bytes
        .get(at..at.checked_add(4).ok_or(Refused::Damaged)?)
        .ok_or(Refused::Damaged)?;
    let value = u32::from_be_bytes(four.try_into().map_err(|_| Refused::Damaged)?);
    usize::try_from(value).map_err(|_| Refused::Damaged)
}

/// The four bytes at `at`, little-endian.
fn le32(bytes: &[u8], at: usize) -> Result<usize, Refused> {
    let four = bytes
        .get(at..at.checked_add(4).ok_or(Refused::Damaged)?)
        .ok_or(Refused::Damaged)?;
    let value = u32::from_le_bytes(four.try_into().map_err(|_| Refused::Damaged)?);
    usize::try_from(value).map_err(|_| Refused::Damaged)
}

/// `start + len`, if it is within `bytes`.
fn end_of(bytes: &[u8], start: usize, len: usize) -> Result<usize, Refused> {
    start
        .checked_add(len)
        .filter(|&end| end <= bytes.len())
        .ok_or(Refused::Damaged)
}

/// The tag EXIF's Orientation has, in the first image's directory.
const ORIENTATION: u16 = 0x0112;

/// The Orientation a TIFF-structured EXIF body holds (from its byte order mark on), if it is one
/// that turns or mirrors the image (2 to 8). An EXIF it cannot read has none.
fn orientation(tiff: &[u8]) -> Option<u16> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| -> Option<u16> {
        let two: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(two)
        } else {
            u16::from_be_bytes(two)
        })
    };
    let u32_at = |at: usize| -> Option<u32> {
        let four: [u8; 4] = tiff.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(four)
        } else {
            u32::from_be_bytes(four)
        })
    };
    if u16_at(2)? != 42 {
        return None;
    }
    let directory = usize::try_from(u32_at(4)?).ok()?;
    let count = usize::from(u16_at(directory)?);
    for n in 0..count {
        let entry = directory.checked_add(2 + 12 * n)?;
        if u16_at(entry)? != ORIENTATION {
            continue;
        }
        // One SHORT, held in the entry's value field.
        if u16_at(entry + 2)? != 3 || u32_at(entry + 4)? != 1 {
            return None;
        }
        let value = u16_at(entry + 8)?;
        return (2..=8).contains(&value).then_some(value);
    }
    None
}

/// A TIFF-structured EXIF body, big-endian, whose only entry is Orientation `value`.
fn orientation_only(value: u16) -> Vec<u8> {
    let mut body = Vec::with_capacity(26);
    body.extend_from_slice(b"MM\0\x2a");
    body.extend_from_slice(&8u32.to_be_bytes());
    body.extend_from_slice(&1u16.to_be_bytes());
    body.extend_from_slice(&ORIENTATION.to_be_bytes());
    body.extend_from_slice(&3u16.to_be_bytes());
    body.extend_from_slice(&1u32.to_be_bytes());
    body.extend_from_slice(&value.to_be_bytes());
    body.extend_from_slice(&[0, 0]);
    body.extend_from_slice(&0u32.to_be_bytes());
    body
}

/// What a JPEG's and some WebPs' EXIF starts with before its TIFF body.
const EXIF_HEADER: &[u8] = b"Exif\0\0";

#[cfg(test)]
pub(super) mod tests;
