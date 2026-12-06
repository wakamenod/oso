//! A PDF's outline and page labels as bytes in the mapping (ADR 0231, step 5): the helper
//! writes them where pixels go, and oso reads them after a [`super::Reply::Listed`], checking
//! each entry again.
//!
//! Must not depend on: `channel`; plain data.
//!
//! - An outline entry is its depth (1 byte), its page from 0 (4), or `u32::MAX` for an entry
//!   that goes to no page, its title's length (2) and the title, UTF-8, all little-endian. A
//!   label is its length (1 byte) and its UTF-8.
//! - Writing stops at the limits or at the end of the mapping, and cuts a title or a label at
//!   a character's edge; entries deeper than the limit are left out.
//! - Reading takes any bytes: a count, a depth, a length or text past the limits, or bytes over
//!   or short, is an error, never a panic.

use super::Error;
use crate::limits::{MAX_LABEL, MAX_OUTLINE, MAX_OUTLINE_DEPTH, MAX_PAGES, MAX_TITLE};

/// One entry of a PDF's outline: how deep it is, from 0, the page it goes to, from 0, if it goes
/// to one, and its title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineEntry {
    pub depth: u8,
    pub page: Option<u32>,
    pub title: String,
}

/// An entry's page on the wire when it goes to none.
const NO_PAGE: u32 = u32::MAX;

/// `text` cut to at most `most` bytes, at a character's edge.
fn cut(text: &str, most: usize) -> &str {
    if text.len() <= most {
        return text;
    }
    let mut end = most;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Writes as much of `entries` as fits in `out` and the limits; returns the bytes written and
/// the entries they hold. Entries too deep, or to a page past the limit, are left out.
pub fn write_outline(entries: &[OutlineEntry], out: &mut [u8]) -> (u32, u32) {
    let mut at = 0;
    let mut count = 0;
    let fits = |entry: &&OutlineEntry| {
        entry.depth <= MAX_OUTLINE_DEPTH && entry.page.is_none_or(|page| page < MAX_PAGES)
    };
    for entry in entries.iter().filter(fits) {
        if count == MAX_OUTLINE {
            break;
        }
        let title = cut(&entry.title, MAX_TITLE);
        let Some(room) = out.get_mut(at..at + 7 + title.len()) else {
            break;
        };
        let (head, text) = room.split_at_mut(7);
        head[0] = entry.depth;
        head[1..5].copy_from_slice(&entry.page.unwrap_or(NO_PAGE).to_le_bytes());
        // At most MAX_TITLE bytes: it fits in 2.
        head[5..7].copy_from_slice(&(title.len() as u16).to_le_bytes());
        text.copy_from_slice(title.as_bytes());
        at += 7 + title.len();
        count += 1;
    }
    (u32::try_from(at).unwrap_or(u32::MAX), count)
}

/// The `count` outline entries in `bytes`, which must hold them exactly.
pub fn read_outline(mut bytes: &[u8], count: u32) -> Result<Vec<OutlineEntry>, Error> {
    if count > MAX_OUTLINE {
        return Err(Error::Bounds);
    }
    let mut entries = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let (head, rest) = bytes.split_first_chunk::<7>().ok_or(Error::Short)?;
        let depth = head[0];
        let page = u32::from_le_bytes([head[1], head[2], head[3], head[4]]);
        let len = usize::from(u16::from_le_bytes([head[5], head[6]]));
        let page = (page != NO_PAGE).then_some(page);
        if depth > MAX_OUTLINE_DEPTH || len > MAX_TITLE || page.is_some_and(|p| p >= MAX_PAGES) {
            return Err(Error::Bounds);
        }
        let (text, rest) = rest.split_at_checked(len).ok_or(Error::Short)?;
        let title = std::str::from_utf8(text).map_err(|_| Error::Unknown)?;
        entries.push(OutlineEntry {
            depth,
            page,
            title: title.to_owned(),
        });
        bytes = rest;
    }
    if bytes.is_empty() {
        Ok(entries)
    } else {
        Err(Error::Long)
    }
}

/// Writes as many of `labels`, one a page, as fit in `out` and the limits; returns the bytes
/// written and the labels they hold.
pub fn write_labels(labels: &[String], out: &mut [u8]) -> (u32, u32) {
    let mut at = 0;
    let mut count = 0;
    for label in labels {
        if count == MAX_PAGES {
            break;
        }
        let label = cut(label, MAX_LABEL);
        let Some(room) = out.get_mut(at..at + 1 + label.len()) else {
            break;
        };
        // At most MAX_LABEL bytes: it fits in 1.
        room[0] = label.len() as u8;
        room[1..].copy_from_slice(label.as_bytes());
        at += 1 + label.len();
        count += 1;
    }
    (u32::try_from(at).unwrap_or(u32::MAX), count)
}

/// The `count` labels in `bytes`, which must hold them exactly.
pub fn read_labels(mut bytes: &[u8], count: u32) -> Result<Vec<String>, Error> {
    if count > MAX_PAGES {
        return Err(Error::Bounds);
    }
    let mut labels = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let (&len, rest) = bytes.split_first().ok_or(Error::Short)?;
        let len = usize::from(len);
        if len > MAX_LABEL {
            return Err(Error::Bounds);
        }
        let (text, rest) = rest.split_at_checked(len).ok_or(Error::Short)?;
        labels.push(
            std::str::from_utf8(text)
                .map_err(|_| Error::Unknown)?
                .to_owned(),
        );
        bytes = rest;
    }
    if bytes.is_empty() {
        Ok(labels)
    } else {
        Err(Error::Long)
    }
}

#[cfg(test)]
mod tests;
