//! WebP: the RIFF chunks walked and kept, and VP8X's flags made to match (ADR 0264).
//!
//! Must not depend on: a decoder: it reads chunk lengths and types, never the bitstreams.

use std::ops::Range;

use super::{EXIF_HEADER, Part, Refused, Stripped, end_of, le32, orientation, orientation_only};

/// VP8X's flags this walk keeps as they are: alpha and animation.
const VP8X_ALPHA_ANIMATION: u8 = 0x10 | 0x02;
/// VP8X's flag for a colour profile.
const VP8X_ICC: u8 = 0x20;
/// VP8X's flag for EXIF.
const VP8X_EXIF: u8 = 0x08;

/// A WebP: a simple one's image chunk, or an extended one's VP8X, colour profile, animation,
/// frames, alpha and image chunks, and the Orientation of its EXIF; no XMP, other chunks or bytes
/// after the RIFF's end.
pub(super) fn strip(bytes: &[u8]) -> Result<Stripped<'_>, Refused> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WEBP") {
        return Err(Refused::NotKind);
    }
    let riff_end = end_of(bytes, 8, le32(bytes, 4)?)?;
    let chunks = riff_chunks(bytes, 12, riff_end)?;
    let (first, rest) = chunks.split_first().ok_or(Refused::Damaged)?;
    let mut body = Stripped::new(bytes);
    match &bytes[first.fourcc.clone()] {
        // A simple WebP: one image chunk, which holds no metadata.
        b"VP8 " | b"VP8L" => body.keep(first.whole.clone()),
        b"VP8X" => extended_webp(bytes, first, rest, &mut body)?,
        _ => return Err(Refused::Damaged),
    }
    let len = 4 + body.pieces().map(<[u8]>::len).sum::<usize>();
    let mut out = Stripped::new(bytes);
    let mut header = b"RIFF".to_vec();
    header.extend_from_slice(&u32_len(len)?.to_le_bytes());
    header.extend_from_slice(b"WEBP");
    // The header as it came, when its length did not change.
    if bytes[..12] == header[..] {
        out.keep(0..12);
    } else {
        out.make(header);
    }
    for part in body.parts {
        match part {
            Part::Kept(range) => out.keep(range),
            Part::Made(made) => out.make(made),
        }
    }
    Ok(out)
}

/// An extended WebP's chunks after its RIFF header, into `out`: VP8X with its flags made to
/// match what is kept, the first colour profile, animation, frames, alpha and image chunks, and
/// an EXIF holding the first EXIF's Orientation alone.
fn extended_webp(
    bytes: &[u8],
    vp8x: &RiffChunk,
    rest: &[RiffChunk],
    out: &mut Stripped<'_>,
) -> Result<(), Refused> {
    let data = &bytes[vp8x.data.clone()];
    if data.len() != 10 {
        return Err(Refused::Damaged);
    }
    let (mut icc, mut exif_seen, mut exif_made, mut image) = (false, false, false, false);
    let mut kept = Vec::new();
    for chunk in rest {
        match &bytes[chunk.fourcc.clone()] {
            b"ICCP" if !icc => {
                icc = true;
                kept.push(Part::Kept(chunk.whole.clone()));
            }
            b"ANIM" | b"ALPH" => kept.push(Part::Kept(chunk.whole.clone())),
            b"VP8 " | b"VP8L" => {
                image = true;
                kept.push(Part::Kept(chunk.whole.clone()));
            }
            b"ANMF" => {
                // A frame: 16 bytes of placement, then its alpha and image chunks.
                let start = chunk.data.start + 16;
                if start > chunk.data.end {
                    return Err(Refused::Damaged);
                }
                for inner in riff_chunks(bytes, start, chunk.data.end)? {
                    if !matches!(&bytes[inner.fourcc], b"ALPH" | b"VP8 " | b"VP8L") {
                        return Err(Refused::Unknown);
                    }
                }
                image = true;
                kept.push(Part::Kept(chunk.whole.clone()));
            }
            b"EXIF" if !exif_seen => {
                exif_seen = true;
                let data = &bytes[chunk.data.clone()];
                let tiff = data.strip_prefix(EXIF_HEADER).unwrap_or(data);
                if let Some(value) = orientation(tiff) {
                    let new = orientation_only(value);
                    let mut made = b"EXIF".to_vec();
                    made.extend_from_slice(&u32_len(new.len())?.to_le_bytes());
                    made.extend_from_slice(&new);
                    exif_made = true;
                    kept.push(Part::Made(made));
                }
            }
            // XMP, a second ICCP or EXIF, and unknown chunks.
            _ => {}
        }
    }
    if !image {
        return Err(Refused::Damaged);
    }
    let mut flags = data[0] & VP8X_ALPHA_ANIMATION;
    if icc {
        flags |= VP8X_ICC;
    }
    if exif_made {
        flags |= VP8X_EXIF;
    }
    let mut made = bytes[vp8x.whole.start..vp8x.data.start].to_vec();
    made.push(flags);
    made.extend_from_slice(&[0, 0, 0]);
    made.extend_from_slice(&data[4..]);
    out.make(made);
    for part in kept {
        match part {
            Part::Kept(range) => out.keep(range),
            Part::Made(made) => out.make(made),
        }
    }
    Ok(())
}

/// A length as RIFF's four bytes.
fn u32_len(len: usize) -> Result<u32, Refused> {
    u32::try_from(len).map_err(|_| Refused::Damaged)
}

/// One RIFF chunk: its type, its data, and all of it with its header and padding.
struct RiffChunk {
    fourcc: Range<usize>,
    data: Range<usize>,
    whole: Range<usize>,
}

/// The RIFF chunks from `at` to `end`, each padded to an even length.
fn riff_chunks(bytes: &[u8], mut at: usize, end: usize) -> Result<Vec<RiffChunk>, Refused> {
    let bytes = bytes.get(..end).ok_or(Refused::Damaged)?;
    let mut chunks = Vec::new();
    while at < end {
        let len = le32(bytes, at + 4)?;
        let data = at + 8..end_of(bytes, at + 8, len)?;
        let padded = end_of(bytes, data.end, len % 2)?;
        chunks.push(RiffChunk {
            fourcc: at..at + 4,
            data,
            whole: at..padded,
        });
        at = padded;
    }
    Ok(chunks)
}

// --- GIF -----------------------------------------------------------------------------------
