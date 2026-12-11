//! PNG: the chunks walked and kept (ADR 0264).
//!
//! Must not depend on: a decoder: it reads chunk lengths and types, never the image data.

use super::{Refused, Stripped, be32, end_of, orientation, orientation_only};
use crate::channel::png::{SIGNATURE, chunk, chunk_crc};

/// The chunks a PNG keeps besides IHDR, IDAT, IEND and a new eXIf: the palette, transparency,
/// colour and HDR chunks, background, physical size and APNG's.
const PNG_KEPT: [&[u8; 4]; 15] = [
    b"PLTE", b"tRNS", b"gAMA", b"cHRM", b"sRGB", b"iCCP", b"cICP", b"mDCV", b"cLLI", b"sBIT",
    b"bKGD", b"pHYs", b"acTL", b"fcTL", b"fdAT",
];

/// A PNG: its header, palette, image data and the chunks [`PNG_KEPT`] names, and the
/// Orientation of its first eXIf; no text, time, other ancillary chunks or bytes after IEND.
pub(super) fn strip(bytes: &[u8]) -> Result<Stripped<'_>, Refused> {
    if !bytes.starts_with(&SIGNATURE) {
        return Err(Refused::NotKind);
    }
    let mut out = Stripped::new(bytes);
    out.keep(0..SIGNATURE.len());
    let mut at = SIGNATURE.len();
    let (mut first, mut data, mut exif) = (true, false, false);
    loop {
        let len = be32(bytes, at)?;
        if len > 0x7FFF_FFFF {
            return Err(Refused::Damaged);
        }
        let kind = bytes.get(at + 4..at + 8).ok_or(Refused::Damaged)?;
        let body = at + 8..end_of(bytes, at + 8, len)?;
        let end = end_of(bytes, body.end, 4)?;
        if !kind.iter().all(u8::is_ascii_alphabetic) {
            return Err(Refused::Damaged);
        }
        let crc_ok = || {
            let crc = chunk_crc(kind, &bytes[body.clone()]);
            be32(bytes, body.end).is_ok_and(|stored| u32::try_from(stored) == Ok(crc))
        };
        if first != (kind == b"IHDR") {
            return Err(Refused::Damaged);
        }
        match kind {
            b"IHDR" => {
                if len != 13
                    || !crc_ok()
                    || be32(bytes, body.start)? == 0
                    || be32(bytes, body.start + 4)? == 0
                {
                    return Err(Refused::Damaged);
                }
                first = false;
                out.keep(at..end);
            }
            b"IDAT" => {
                data = true;
                out.keep(at..end);
            }
            b"IEND" => {
                if !data {
                    return Err(Refused::Damaged);
                }
                out.keep(at..end);
                return Ok(out);
            }
            b"eXIf" if !exif => {
                exif = true;
                if crc_ok()
                    && let Some(value) = orientation(&bytes[body.clone()])
                {
                    let mut made = Vec::new();
                    chunk(&mut made, b"eXIf", &orientation_only(value));
                    out.make(made);
                }
            }
            kind if PNG_KEPT.iter().any(|kept| kept.as_slice() == kind) => out.keep(at..end),
            // A critical chunk (upper-case first letter) cannot be left out.
            kind if kind[0].is_ascii_uppercase() => return Err(Refused::Unknown),
            // tEXt, zTXt, iTXt, tIME, eXIf, iDOT, caBX and every other ancillary chunk.
            _ => {}
        }
        at = end;
    }
}
