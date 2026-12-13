//! The label lines of the pictures a tool's result or the person's message brought (ADR 0231,
//! step 8): `image · NAME · SIZE`, one a picture, where `RET` opens the kept file.
//!
//! Must not depend on: the theme, the UI or files; plain functions over a row's pictures.
//!
//! - NAME is the file a `Read` named, else the kept file's name; an address shows as written,
//!   and is never fetched.
//! - A call shows at most [`SHOWN`] of its pictures, then `… N more images`, where `RET` shows
//!   them all. Pictures past what `wire` read are counted on a line of their own.
//! - The label's words are oso's; a name or an address, which come from the model or a tool,
//!   is dim, as on a call's line.
//! - A folded turn shows its own calls' pictures under its line, at most six, as the rows keep
//!   them, then `… N more images`, where `RET` opens the turn (ADR 0200, as amended).

use std::ops::Range;
use std::path::Path;

use super::{Face, Rendered, capped, one_line};
use crate::sessions::native::rows::TurnPictures;
use crate::sessions::native::wire::MAX_NAME;
use crate::sessions::native::wire::images::{Image, Images, Source};

/// The most pictures a call shows before `RET` on its `… N more images`.
pub const SHOWN: usize = 6;

/// What a label line of a row is, for `RET` on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureLine {
    /// The label of the `n`th picture read.
    Shown(usize),
    /// `… N more images`, which shows them all.
    More,
    /// The label of a folded turn's `n`th picture, under its line.
    Turn(usize),
    /// A folded turn's `… N more images`, which opens the turn.
    TurnMore,
}

/// Where a folded turn's pictures start their text, and their thumbnails.
pub const TURN_COLUMN: usize = 3;

/// The labels of `images`, each line after `body`: all, or the first [`SHOWN`] and a line
/// that says how many more. `read` is the file a `Read` named, which names a result's one
/// picture.
pub(super) fn labels(
    out: &mut Rendered,
    images: &Images,
    (read, all): (Option<&str>, bool),
    body: &str,
) {
    let shown = if all { images.read.len() } else { SHOWN };
    let named = read.filter(|_| images.read.len() == 1);
    for (n, image) in images.read.iter().enumerate().take(shown) {
        let start = out.text.len();
        out.put(body, Some(Face::Dim));
        label(out, image, named);
        out.pictures
            .push((start..out.text.len(), PictureLine::Shown(n)));
        out.put("\n", None);
    }
    let more = images.read.len().saturating_sub(shown);
    if more > 0 {
        let start = out.text.len();
        out.put(body, Some(Face::Dim));
        out.put(
            &format!(
                "… {} more {}",
                more + images.unread,
                plural(more + images.unread)
            ),
            None,
        );
        out.pictures
            .push((start..out.text.len(), PictureLine::More));
        out.put("\n", None);
    } else if images.unread > 0 {
        out.put(body, Some(Face::Dim));
        let unread = images.unread;
        out.put(
            &format!("… {unread} more {}, not read\n", plural(unread)),
            None,
        );
    }
}

/// The labels of a folded turn's pictures, under its line: those it keeps, then a line that
/// says how many more.
pub(super) fn turn_labels(out: &mut Rendered, pictures: &TurnPictures) {
    let body = " ".repeat(TURN_COLUMN);
    for (n, (image, read)) in pictures.shown.iter().enumerate() {
        let start = out.text.len();
        out.put(&body, Some(Face::Dim));
        label(out, image, read.as_deref().and_then(read_name));
        out.pictures
            .push((start..out.text.len(), PictureLine::Turn(n)));
        out.put("\n", None);
    }
    if pictures.more > 0 {
        let start = out.text.len();
        out.put(&body, Some(Face::Dim));
        let more = pictures.more;
        out.put(&format!("… {more} more {}", plural(more)), None);
        out.pictures
            .push((start..out.text.len(), PictureLine::TurnMore));
        out.put("\n", None);
    }
}

/// One picture's label, without its line's end.
fn label(out: &mut Rendered, image: &Image, read: Option<&str>) {
    out.put("image · ", None);
    match &image.source {
        Source::Data { len, .. } => match read.or(image.name.as_deref()) {
            Some(name) => {
                out.put(&one_line(capped(name, MAX_NAME).0), Some(Face::Dim));
                out.put(&format!(" · {}", size(*len)), None);
            }
            None => out.put(&format!("{} · not kept", size(*len)), None),
        },
        Source::Url(address) => {
            out.put(&one_line(address), Some(Face::Dim));
            out.put(" · not fetched", None);
        }
        Source::TooLarge { len } => {
            out.put(&format!("about {}, too large to show", size(*len)), None);
        }
        Source::Unreadable => out.put("unreadable", None),
    }
}

/// The name a `Read` of `path` gives its picture: its file's name.
pub(super) fn read_name(path: &str) -> Option<&str> {
    Path::new(path).file_name()?.to_str()
}

/// `len` bytes, for a label.
fn size(len: usize) -> String {
    #[expect(clippy::cast_precision_loss, reason = "a size shown to one decimal")]
    let float = len as f64;
    match len {
        0..1024 => format!("{len} B"),
        1024..1_048_576 => format!("{:.1} KiB", float / 1024.0),
        _ => format!("{:.1} MiB", float / 1_048_576.0),
    }
}

/// `image` or `images`.
fn plural(n: usize) -> &'static str {
    if n == 1 { "image" } else { "images" }
}

/// The label line of `pictures` that `at`, a byte of a row's text, is on.
pub fn picture_at(pictures: &[(Range<usize>, PictureLine)], at: usize) -> Option<PictureLine> {
    (pictures.iter())
        .find(|(range, _)| range.start <= at && at <= range.end)
        .map(|(_, line)| *line)
}

#[cfg(test)]
mod tests;
