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
//! - A picture is kept as `<id>-<n>.<ext>`, `id` the tool call's or the message's: an id of
//!   anything but ASCII letters, digits, `_` and `-`, or longer than [`MAX_ID`], names no file,
//!   and such a picture is not kept. Nothing is made of a name that is refused.
//! - A file a `SendUserFile` call named (ADR 0318) is a picture or a card, read by
//!   `sessions::sent_files`: [`SentFrom`] says which file, [`Source::File`] a card, and a
//!   picture of it is kept as `<id>-sent-<n>.<ext>`.

use std::ops::Range;
use std::sync::Arc;

use oso_platform::clipboard::ImageKind;
use serde_json::{Map, Value};

use super::{MAX_NAME, capped, string};
use crate::carry::base64::unbase64;

/// The most bytes of one picture kept, once decoded from base64 (ADR 0231, "Limits").
pub const MAX_IMAGE: usize = 20 << 20;
/// The most pictures of one message or one result read; past them only how many is kept.
pub const MAX_IMAGES: usize = 64;
/// The longest id a kept picture's name is made of.
pub const MAX_ID: usize = 64;
/// The types kept, as the session's directory's files are named.
pub const KEPT: [ImageKind; 4] = [
    ImageKind::Png,
    ImageKind::Jpeg,
    ImageKind::Gif,
    ImageKind::Webp,
];

/// The pictures a message or a result brought.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Images {
    /// The first [`MAX_IMAGES`].
    pub read: Vec<Image>,
    /// How many came past them, not read.
    pub unread: usize,
    /// Which of those read are at point, each in its grid.
    pub at_point: AtPoint,
}

/// Which picture of each grid of a list of them is at point, by its place in the list (ADR
/// 0325): a grid's first until point went to another.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AtPoint(Vec<usize>);

impl AtPoint {
    /// The picture at point of the grid of the list's pictures `grid`.
    pub fn of(&self, grid: &Range<usize>) -> usize {
        (self.0.iter().copied())
            .find(|picture| grid.contains(picture))
            .unwrap_or(grid.start)
    }

    /// Puts `picture` of the grid `grid` at point; the other grids keep theirs.
    pub fn put(&mut self, grid: &Range<usize>, picture: usize) {
        self.0.retain(|other| !grid.contains(other));
        if grid.contains(&picture) && picture != grid.start {
            self.0.push(picture);
        }
    }
}

impl Images {
    /// How many came.
    pub fn len(&self) -> usize {
        self.read.len() + self.unread
    }

    /// Whether none came.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A picture a message or a result brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image {
    pub source: Source,
    /// Its file's name in the session's directory, `<id>-<n>.<ext>`: `None` for one with no
    /// bytes to keep, or whose id names no file.
    pub name: Option<String>,
    /// Its bytes, until they are handed to be kept: never past the UI thread's first look.
    pub bytes: Option<Arc<[u8]>>,
    /// The file a `SendUserFile` call named, if one did (ADR 0318).
    pub sent: Option<Box<SentFrom>>,
}

/// The file a `SendUserFile` call named, that a picture or a card shows (ADR 0318).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentFrom {
    /// The path as the call wrote it.
    pub path: String,
    /// The call's caption, on its first file only.
    pub caption: Option<String>,
}

/// Why a file a `SendUserFile` call named shows as a card, not a picture (ADR 0318).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// On another computer or a device: never looked at.
    Elsewhere,
    /// Its name, or that of where it leads, may hold secrets: never opened.
    Secret,
    NotFound,
    /// A directory, a device, a pipe, a socket or a link at its last name.
    NotRegular,
    NotTheirs,
    /// A picture of more than [`MAX_IMAGE`] bytes.
    TooLarge,
    /// The call's pictures before it took all it may read.
    TooManyBytes,
    /// A turn read from the transcript, whose kept copy is gone.
    NoLongerKept,
    /// The disk would not give it.
    NotRead,
}

impl Why {
    /// What its card says.
    pub fn words(self) -> &'static str {
        match self {
            Self::Elsewhere => "on another computer",
            Self::Secret => "secret",
            Self::NotFound => "not found",
            Self::NotRegular => "not a regular file",
            Self::NotTheirs => "not this user's",
            Self::TooLarge => "too large to show",
            Self::TooManyBytes => "not kept, too many bytes",
            Self::NoLongerKept => "no longer kept",
            Self::NotRead => "not read",
        }
    }
}

/// What a picture is, as its label says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// Bytes of a type kept, so many of them.
    Data { kind: ImageKind, len: usize },
    /// An address, cut to [`MAX_NAME`], which nothing fetches.
    Url(String),
    /// More than [`MAX_IMAGE`] bytes, about so many.
    TooLarge { len: usize },
    /// Of a type not kept, or not base64.
    Unreadable,
    /// A file a `SendUserFile` call named that shows as a card (ADR 0318): its size, if it was
    /// looked at, and why it is no picture, if a check said.
    File { len: Option<u64>, why: Option<Why> },
}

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

/// Takes the bytes of `images`, each with the name it is kept under, into `out`: they leave
/// the rows, which keep the labels, for the keeper's thread.
pub fn take_bytes(images: &mut Images, out: &mut Vec<(String, Arc<[u8]>)>) {
    for image in &mut images.read {
        if let (Some(name), Some(bytes)) = (&image.name, image.bytes.take()) {
            out.push((name.clone(), bytes));
        }
    }
}

/// The type a media type names, of those kept.
fn kind_of(media_type: &str) -> Option<ImageKind> {
    let name = media_type.strip_prefix("image/")?;
    KEPT.into_iter().find(|kind| kind.name() == name)
}

/// The name the `n`th picture of `id` is kept under, `<id>-<n>.<ext>`; `None` for an id that
/// is empty, longer than [`MAX_ID`], or of anything but ASCII letters, digits, `_` and `-`.
pub fn file_name(id: &str, n: usize, kind: ImageKind) -> Option<String> {
    plain_id(id).then(|| format!("{id}-{n}.{}", kind.extension()))
}

/// The name the `n`th file of `SendUserFile` call `id` is kept under, a picture of `kind`,
/// `<id>-sent-<n>.<ext>` (ADR 0318); `None` as for [`file_name`].
pub fn sent_name(id: &str, n: usize, kind: ImageKind) -> Option<String> {
    file_name(&format!("{id}-sent"), n, kind)
}

/// Whether `id` may name a kept picture's file.
fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// Whether `name` is one [`file_name`] makes, so safe as one path component.
pub fn is_kept_name(name: &str) -> bool {
    let Some((stem, extension)) = name.rsplit_once('.') else {
        return false;
    };
    let Some((id, n)) = stem.rsplit_once('-') else {
        return false;
    };
    plain_id(id)
        && !n.is_empty()
        && n.bytes().all(|byte| byte.is_ascii_digit())
        && KEPT.iter().any(|kind| kind.extension() == extension)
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
