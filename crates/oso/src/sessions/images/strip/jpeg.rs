//! JPEG: the markers walked and the segments kept (ADR 0264).
//!
//! Must not depend on: a decoder: it reads markers and lengths, never the scans' data.

use super::{EXIF_HEADER, Refused, Stripped, be16, end_of, orientation, orientation_only};

/// A JPEG: its frames, tables, scans, the colour profile and Adobe's colour transform, and the
/// Orientation of its first EXIF; no APP0, other APP1 to APP15, COM, or bytes after EOI.
pub(super) fn strip(bytes: &[u8]) -> Result<Stripped<'_>, Refused> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(Refused::NotKind);
    }
    let mut out = Stripped::new(bytes);
    out.keep(0..2);
    let mut at = 2;
    let (mut frame, mut scanned, mut exif) = (false, false, false);
    loop {
        if bytes.get(at) != Some(&0xFF) {
            return Err(Refused::Damaged);
        }
        // Fill bytes: any number of 0xFF before a marker.
        while bytes.get(at + 1) == Some(&0xFF) {
            at += 1;
        }
        let marker = at;
        let code = *bytes.get(at + 1).ok_or(Refused::Damaged)?;
        at += 2;
        match code {
            0xD9 => {
                if !frame || !scanned {
                    return Err(Refused::Damaged);
                }
                out.keep(marker..at);
                return Ok(out);
            }
            // A restart marker outside a scan, a stuffed zero, or SOI again.
            0x00 | 0xD0..=0xD8 => return Err(Refused::Damaged),
            // TEM and the reserved markers.
            0x01..=0xBF => return Err(Refused::Unknown),
            _ => {}
        }
        let len = be16(bytes, at)?;
        if len < 2 {
            return Err(Refused::Damaged);
        }
        let end = end_of(bytes, at, len)?;
        let payload = &bytes[at + 2..end];
        match code {
            // SOF0 to SOF15, which C4 (DHT), C8 (JPG) and CC (DAC) are not.
            0xC0..=0xCF if !matches!(code, 0xC4 | 0xC8 | 0xCC) => {
                if payload.len() < 6 {
                    return Err(Refused::Damaged);
                }
                frame = true;
                out.keep(marker..end);
            }
            // DHT, DAC, DQT, DNL, DRI.
            0xC4 | 0xCC | 0xDB | 0xDC | 0xDD => out.keep(marker..end),
            0xDA => {
                if !frame {
                    return Err(Refused::Damaged);
                }
                let data = scan_end(bytes, end)?;
                out.keep(marker..data);
                scanned = true;
                at = data;
                continue;
            }
            0xE2 if payload.starts_with(b"ICC_PROFILE\0") => out.keep(marker..end),
            0xEE if payload.starts_with(b"Adobe") => out.keep(marker..end),
            0xE1 if !exif && payload.starts_with(EXIF_HEADER) => {
                exif = true;
                if let Some(value) = orientation(&payload[EXIF_HEADER.len()..]) {
                    let body = orientation_only(value);
                    let len = u16::try_from(2 + EXIF_HEADER.len() + body.len())
                        .map_err(|_| Refused::Damaged)?;
                    let mut segment = vec![0xFF, 0xE1];
                    segment.extend_from_slice(&len.to_be_bytes());
                    segment.extend_from_slice(EXIF_HEADER);
                    segment.extend_from_slice(&body);
                    out.make(segment);
                }
            }
            // The other APPn (JFIF, EXIF, XMP, MPF, IPTC, JUMBF, ...) and COM.
            0xE0..=0xEF | 0xFE => {}
            // JPG, JPGn and what else is left: parts of a frame this walk does not know.
            _ => return Err(Refused::Unknown),
        }
        at = end;
    }
}

/// Where a scan's entropy-coded data, starting at `at`, ends: at the first marker that is not
/// a stuffed zero or a restart.
fn scan_end(bytes: &[u8], mut at: usize) -> Result<usize, Refused> {
    loop {
        let found = bytes
            .get(at..)
            .and_then(|rest| rest.iter().position(|&b| b == 0xFF))
            .ok_or(Refused::Damaged)?;
        at += found;
        match bytes.get(at + 1) {
            Some(0x00 | 0xD0..=0xD7) => at += 2,
            // Fill bytes before a marker.
            Some(0xFF) => at += 1,
            Some(_) => return Ok(at),
            None => return Err(Refused::Damaged),
        }
    }
}
