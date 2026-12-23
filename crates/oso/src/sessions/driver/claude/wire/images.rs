//! The pictures a native session's messages bring (ADR 0231, step 8): an `image` block of a
//! tool's result or of the person's message, read into what its label says and the bytes the
//! session's directory keeps.
//!
//! Must not depend on: `rows`, `render`, files or threads; plain functions over a parsed value.
//!
//! - Base64 is decoded here, on the thread that reads the line, never the UI thread: at most
//!   [`MAX_IMAGE`] bytes once decoded, measured from the base64's length before anything is
//!   decoded. A larger picture keeps only its size. Past [`MAX_IMAGES`] of a message or a
//!   result, only how many more there are is kept: a line of many small pictures makes no more
//!   files than that.
//! - Only PNG, JPEG, GIF and WebP are kept; any other type reads as unreadable. An address is
//!   kept as text and never fetched.
//! - Which pictures are kept, under what name and up to what size is `event::images`'s.

use std::sync::Arc;

use oso_platform::clipboard::ImageKind;
use serde_json::{Map, Value};

use super::{MAX_NAME, capped, string};
use crate::carry::base64::unbase64;
use crate::sessions::driver::event::images::{
    Image, Images, KEPT, MAX_IMAGE, MAX_IMAGES, Source, file_name,
};

/// The `n`th picture of a message or a result whose id is `id`, read from `block`, an
/// `image` block; `None` for a block of another type.
pub(super) fn image(block: &Map<String, Value>, id: &str, n: usize) -> Option<Image> {
    if string(block, "type") != "image" {
        return None;
    }
    let unread = |source| Image {
        source,
        name: None,
        bytes: None,
        sent: None,
    };
    let Some(source) = block.get("source").and_then(Value::as_object) else {
        return Some(unread(Source::Unreadable));
    };
    match string(source, "type").as_str() {
        "url" => Some(unread(Source::Url(
            capped(
                source.get("url").and_then(Value::as_str).unwrap_or(""),
                MAX_NAME,
            )
            .0
            .to_owned(),
        ))),
        "base64" => {
            let data = source.get("data").and_then(Value::as_str).unwrap_or("");
            let len = data.len() / 4 * 3;
            if len > MAX_IMAGE {
                return Some(unread(Source::TooLarge { len }));
            }
            let kind = kind_of(&string(source, "media_type"));
            let Some((kind, bytes)) = kind.zip(unbase64(data)) else {
                return Some(unread(Source::Unreadable));
            };
            let name = file_name(id, n, kind);
            Some(Image {
                source: Source::Data {
                    kind,
                    len: bytes.len(),
                },
                // A picture with no name to keep it under is not held.
                bytes: name.is_some().then(|| Arc::from(bytes)),
                name,
                sent: None,
            })
        }
        _ => Some(unread(Source::Unreadable)),
    }
}

/// The pictures of `blocks`, a result's or a message's content, whose id is `id`: the first
/// [`MAX_IMAGES`] read, the others counted.
pub(super) fn images<'a>(blocks: impl Iterator<Item = &'a Value>, id: &str) -> Images {
    let mut found = Images::default();
    for block in blocks.filter_map(Value::as_object) {
        if found.read.len() == MAX_IMAGES {
            found.unread += usize::from(string(block, "type") == "image");
        } else if let Some(image) = image(block, id, found.read.len()) {
            found.read.push(image);
        }
    }
    found
}

/// The type a media type names, of those kept.
fn kind_of(media_type: &str) -> Option<ImageKind> {
    let name = media_type.strip_prefix("image/")?;
    KEPT.into_iter().find(|kind| kind.name() == name)
}

/// The bytes of `line`, a transcript's line of JSON, that are pictures' base64: each string
/// after `"data":"` in a line with an `"type":"image"` in it. Neither can stand unescaped in a
/// string's text, so each found is the JSON's own.
pub fn encoded_len(line: &[u8]) -> usize {
    const IMAGE: &[u8] = b"\"type\":\"image\"";
    const DATA: &[u8] = b"\"data\":\"";
    if find(line, IMAGE).is_none() {
        return 0;
    }
    let mut total = 0;
    let mut rest = line;
    while let Some(at) = find(rest, DATA) {
        rest = &rest[at + DATA.len()..];
        let len = rest
            .iter()
            .position(|&byte| byte == b'"')
            .unwrap_or(rest.len());
        total += len;
        rest = &rest[len..];
    }
    total
}

/// Where `needle` first is in `haystack`.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let first = *needle.first()?;
    let mut from = 0;
    while let Some(at) = haystack[from..].iter().position(|&byte| byte == first) {
        let start = from + at;
        if haystack[start..].starts_with(needle) {
            return Some(start);
        }
        from = start + 1;
    }
    None
}

#[cfg(test)]
mod tests;
