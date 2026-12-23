//! The pictures a session's messages bring, as every driver gives them (ADR 0231, step 8; ADR
//! 0341): what a label says of each, its bytes until the session's directory keeps them, and the
//! name it is kept under.
//!
//! Must not depend on: JSON, a backend's lines, files, threads or the UI; plain types.
//!
//! - A picture is kept as `<id>-<n>.<ext>`, `id` the tool call's or the message's: an id of
//!   anything but ASCII letters, digits, `_` and `-`, or longer than [`MAX_ID`], names no file,
//!   and such a picture is not kept. Nothing is made of a name that is refused.
//! - A file a `SendUserFile` call named (ADR 0318) is a picture or a card, read by
//!   `sessions::sent_files`: [`SentFrom`] says which file, [`Source::File`] a card, and a
//!   picture of it is kept as `<id>-sent-<n>.<ext>`.
//! - [`AtPoint`] is the rows' own and no driver's: it is here as it is part of [`Images`].

use std::ops::Range;
use std::sync::Arc;

use oso_platform::clipboard::ImageKind;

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
    /// An address, cut by the reader, which nothing fetches.
    Url(String),
    /// More than [`MAX_IMAGE`] bytes, about so many.
    TooLarge { len: usize },
    /// Of a type not kept, or not base64.
    Unreadable,
    /// A file a `SendUserFile` call named that shows as a card (ADR 0318): its size, if it was
    /// looked at, and why it is no picture, if a check said.
    File { len: Option<u64>, why: Option<Why> },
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

#[cfg(test)]
mod tests;
