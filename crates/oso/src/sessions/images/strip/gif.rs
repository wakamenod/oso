//! GIF: the blocks walked and kept (ADR 0264).
//!
//! Must not depend on: a decoder: it reads block lengths and labels, never the LZW data.

use super::{Refused, Stripped, end_of};

/// A GIF: its screen, colour tables, images, graphic controls and loop; no comments, plain
/// text, other application extensions or bytes after the trailer.
pub(super) fn strip(bytes: &[u8]) -> Result<Stripped<'_>, Refused> {
    if !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return Err(Refused::NotKind);
    }
    let flags = *bytes.get(10).ok_or(Refused::Damaged)?;
    let mut at = end_of(bytes, 13, colour_table(flags))?;
    let mut out = Stripped::new(bytes);
    out.keep(0..at);
    let mut images = false;
    loop {
        let start = at;
        match bytes.get(at).ok_or(Refused::Damaged)? {
            0x3B => {
                if !images {
                    return Err(Refused::Damaged);
                }
                out.keep(start..at + 1);
                return Ok(out);
            }
            0x2C => {
                let flags = *bytes.get(at + 9).ok_or(Refused::Damaged)?;
                at = end_of(bytes, at + 10, colour_table(flags))?;
                // The LZW code size, then the data's sub-blocks.
                let code_size = *bytes.get(at).ok_or(Refused::Damaged)?;
                if !(1..=11).contains(&code_size) {
                    return Err(Refused::Damaged);
                }
                at = sub_blocks_end(bytes, at + 1)?;
                images = true;
                out.keep(start..at);
            }
            0x21 => {
                let label = *bytes.get(at + 1).ok_or(Refused::Damaged)?;
                let blocks = at + 2;
                at = sub_blocks_end(bytes, blocks)?;
                match label {
                    // Graphic Control: delay, disposal and transparency, one block of 4.
                    0xF9 => {
                        if at != blocks + 6 || bytes[blocks] != 4 {
                            return Err(Refused::Damaged);
                        }
                        out.keep(start..at);
                    }
                    // The loop count: an 11-byte name, then one block of 3 starting with 1.
                    0xFF if looping(&bytes[blocks..at]) => out.keep(start..at),
                    // Comments, plain text, other applications' data (XMP, ICC) and unknown.
                    _ => {}
                }
            }
            _ => return Err(Refused::Damaged),
        }
    }
}

/// The length of the colour table a GIF's `flags` byte announces.
fn colour_table(flags: u8) -> usize {
    if flags & 0x80 == 0 {
        0
    } else {
        3 << ((flags & 0x07) + 1)
    }
}

/// Where the sub-blocks starting at `at` end, after their zero-length terminator.
fn sub_blocks_end(bytes: &[u8], mut at: usize) -> Result<usize, Refused> {
    loop {
        let len = usize::from(*bytes.get(at).ok_or(Refused::Damaged)?);
        at += 1;
        if len == 0 {
            return Ok(at);
        }
        at = end_of(bytes, at, len)?;
    }
}

/// Whether an application extension's blocks are Netscape's loop count and nothing else.
fn looping(blocks: &[u8]) -> bool {
    matches!(
        blocks,
        [11, name @ .., 3, 1, _, _, 0]
            if name == b"NETSCAPE2.0" || name == b"ANIMEXTS1.0"
    )
}
