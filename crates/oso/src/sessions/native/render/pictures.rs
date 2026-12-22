//! The label lines of the pictures a tool's result or the person's message brought (ADR 0231,
//! step 8): `image · NAME · SIZE`, one a picture or a grid of them, where `RET` opens the kept
//! file.
//!
//! Must not depend on: the theme, the UI or files; plain functions over a row's pictures.
//!
//! - NAME is the file a `Read` named, else the kept file's name; an address shows as written,
//!   and is never fetched.
//! - A call shows at most [`SHOWN`] of its pictures, then `… N more images`, where `RET` shows
//!   them all. Pictures past what `wire` read are counted on a line of their own.
//! - The label's words are oso's; a name or an address, which come from the model or a tool,
//!   is dim, as on a call's line.
//! - Two or more pictures kept that follow one another have one label, `6 images · NAME · SIZE`,
//!   the name and the size those of the one at point, or `12 of 15 images · …` where some are left
//!   out (ADR 0325); a caption, a card or a picture not kept ends them, with its own line.
//! - A folded turn shows its own calls' pictures under its line, at most twelve, as the rows keep
//!   them, then `… N more images`, where `RET` opens the turn (ADR 0200, as amended).
//! - A file a `SendUserFile` call sent (ADR 0318) is a picture named by its path's file name, or a
//!   card, `file · PATH · SIZE` and why it is no picture if a check said. The call's caption is a
//!   line `sent · CAPTION` before its first file, which counts toward no twelve; past twelve of
//!   a call's files, the line counts `files`.

use std::ops::Range;
use std::path::Path;

use super::{Face, Rendered, capped, one_line};
use crate::sessions::driver::claude::wire::MAX_NAME;
use crate::sessions::driver::claude::wire::images::{Image, Images, Source};
use crate::sessions::native::rows::TurnPictures;

/// The most pictures a call shows before `RET` on its `… N more images`.
pub const SHOWN: usize = 12;

/// What a label line of a row is, for `RET` on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureLine {
    /// The label of the `n`th picture read.
    Shown(usize),
    /// The one label of `count` pictures read shown as a grid, from the `first`th (ADR 0325).
    Grid { first: usize, count: usize },
    /// `… N more images`, which shows them all.
    More,
    /// The label of a folded turn's `n`th picture, under its line.
    Turn(usize),
    /// As [`PictureLine::Grid`], of a folded turn's pictures.
    TurnGrid { first: usize, count: usize },
    /// A folded turn's `… N more images`, which opens the turn.
    TurnMore,
}

impl PictureLine {
    /// Whether it is under a folded turn's line, not a call's or the person's message's.
    pub const fn of_turn(self) -> bool {
        matches!(self, Self::Turn(_) | Self::TurnGrid { .. } | Self::TurnMore)
    }

    /// The pictures of its grid, if it is one's label.
    pub fn grid(self) -> Option<Range<usize>> {
        match self {
            Self::Grid { first, count } | Self::TurnGrid { first, count } => {
                Some(first..first + count)
            }
            _ => None,
        }
    }
}

/// Where a folded turn's pictures start their text, and their thumbnails.
pub const TURN_COLUMN: usize = 2;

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
    let noun = noun(images.read.iter());
    for run in runs(images.read.iter()) {
        let first = run.start;
        let count = run.len().min(shown.saturating_sub(first));
        // Those past what `wire` read go on from a grid that ends with the last.
        let unread = images.unread * usize::from(run.end == images.read.len());
        let lines = (
            PictureLine::Shown(first),
            PictureLine::Grid { first, count },
        );
        let at = images.at_point.of(&(first..first + count));
        if let (Some(head), Some(image), true) =
            (images.read.get(first), images.read.get(at), count > 0)
        {
            caption(out, head, body);
            let of = (count, run.len() + unread);
            line(out, (image, named), of, body, lines);
        }
    }
    let more = images.read.len().saturating_sub(shown);
    if more > 0 {
        let start = out.text.len();
        out.put(body, Some(Face::Dim));
        out.put(
            &format!(
                "… {} more {}",
                more + images.unread,
                noun(more + images.unread)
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
            &format!("… {unread} more {}, not read\n", noun(unread)),
            None,
        );
    }
}

/// The labels of a folded turn's pictures, under its line: those it keeps, then a line that
/// says how many more.
pub(super) fn turn_labels(out: &mut Rendered, pictures: &TurnPictures) {
    let body = " ".repeat(TURN_COLUMN);
    let shown = || pictures.shown.iter().map(|(image, _)| image);
    // What the rest are is not kept: those past a turn's files may be cards.
    let more = pictures.more * usize::from(shown().all(|image| image.sent.is_none()));
    for run in runs(shown()) {
        let (first, count) = (run.start, run.len());
        let at = pictures.at_point.of(&run);
        let (Some((head, _)), Some((image, read))) =
            (pictures.shown.get(first), pictures.shown.get(at))
        else {
            continue;
        };
        caption(out, head, &body);
        let more = more * usize::from(run.end == pictures.shown.len());
        let lines = (
            PictureLine::Turn(first),
            PictureLine::TurnGrid { first, count },
        );
        let read = read.as_deref().and_then(read_name);
        line(out, (image, read), (count, count + more), &body, lines);
    }
    if pictures.more > 0 {
        let start = out.text.len();
        out.put(&body, Some(Face::Dim));
        let more = pictures.more;
        let noun = noun(shown());
        out.put(&format!("… {more} more {}", noun(more)), None);
        out.pictures
            .push((start..out.text.len(), PictureLine::TurnMore));
        out.put("\n", None);
    }
}

/// `images`, in runs: those kept that follow one another, which show as a grid when they are
/// two or more (ADR 0325), a new one at each caption; and each other alone.
fn runs<'a>(images: impl Iterator<Item = &'a Image>) -> Vec<Range<usize>> {
    let mut runs: Vec<(Range<usize>, bool)> = Vec::new();
    for (n, image) in images.enumerate() {
        let kept = matches!(image.source, Source::Data { .. }) && image.name.is_some();
        let captioned = (image.sent.as_ref()).is_some_and(|sent| sent.caption.is_some());
        match runs.last_mut() {
            Some((run, true)) if kept && !captioned => run.end = n + 1,
            _ => runs.push((n..n + 1, kept)),
        }
    }
    runs.into_iter().map(|(run, _)| run).collect()
}

/// The label line, after `body`, of `count` pictures of `all`, of which `image`, named `read` if
/// a `Read` named it, is the one at point: `lines` says what it is of one, and of several.
fn line(
    out: &mut Rendered,
    (image, read): (&Image, Option<&str>),
    (count, all): (usize, usize),
    body: &str,
    lines: (PictureLine, PictureLine),
) {
    let start = out.text.len();
    out.put(body, Some(Face::Dim));
    if count == 1 {
        label(out, image, read);
    } else {
        let of = match all > count {
            true => format!("{count} of {all} images · "),
            false => format!("{count} images · "),
        };
        out.put(&of, None);
        named(out, image, read);
    }
    let line = if count == 1 { lines.0 } else { lines.1 };
    out.pictures.push((start..out.text.len(), line));
    out.put("\n", None);
}

/// The line `sent · CAPTION` before the first file a `SendUserFile` call sent, if it has a
/// caption (ADR 0318).
fn caption(out: &mut Rendered, image: &Image, body: &str) {
    let Some(caption) = (image.sent.as_ref()).and_then(|sent| sent.caption.as_deref()) else {
        return;
    };
    out.put(body, Some(Face::Dim));
    out.put("sent · ", None);
    out.put(&one_line(capped(caption, MAX_NAME).0), Some(Face::Dim));
    out.put("\n", None);
}

/// One picture's label, or a sent file's card, without its line's end.
fn label(out: &mut Rendered, image: &Image, read: Option<&str>) {
    let sent = image.sent.as_ref().map(|sent| sent.path.as_str());
    if let (Source::File { len, why }, Some(path)) = (&image.source, sent) {
        out.put("file · ", None);
        out.put(&one_line(capped(path, MAX_NAME).0), Some(Face::Dim));
        if let Some(len) = len {
            out.put(
                &format!(" · {}", size(usize::try_from(*len).unwrap_or(usize::MAX))),
                None,
            );
        }
        if let Some(why) = why {
            out.put(&format!(" · {}", why.words()), None);
        }
        return;
    }
    out.put("image · ", None);
    named(out, image, read);
}

/// The name a kept picture's label gives it: that of the file `read`, if a `Read` named it, or
/// of the one a `SendUserFile` call sent, else the kept file's.
pub fn picture_name(image: &Image, read: Option<&str>) -> Option<String> {
    let sent = image.sent.as_ref().map(|sent| sent.path.as_str());
    let name = (read.or_else(|| sent.and_then(read_name))).or(image.name.as_deref())?;
    Some(one_line(capped(name, MAX_NAME).0))
}

/// A picture's name and size, or why it shows none, as its label ends.
fn named(out: &mut Rendered, image: &Image, read: Option<&str>) {
    match &image.source {
        Source::Data { len, .. } => match picture_name(image, read) {
            Some(name) => {
                out.put(&name, Some(Face::Dim));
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
        Source::Unreadable | Source::File { .. } => out.put("unreadable", None),
    }
}

/// The name a `Read` of `path` gives its picture: its file's name.
pub fn read_name(path: &str) -> Option<&str> {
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

/// How the line after `shown` counts more: as files if any of them is a file a `SendUserFile`
/// call sent (ADR 0318), else as images.
fn noun<'a>(mut shown: impl Iterator<Item = &'a Image>) -> fn(usize) -> &'static str {
    if shown.any(|image| image.sent.is_some()) {
        files
    } else {
        plural
    }
}

/// `image` or `images`.
fn plural(n: usize) -> &'static str {
    if n == 1 { "image" } else { "images" }
}

/// `file` or `files`.
fn files(n: usize) -> &'static str {
    if n == 1 { "file" } else { "files" }
}

/// The label line of `pictures` that `at`, a byte of a row's text, is on.
pub fn picture_at(pictures: &[(Range<usize>, PictureLine)], at: usize) -> Option<PictureLine> {
    (pictures.iter())
        .find(|(range, _)| range.start <= at && at <= range.end)
        .map(|(_, line)| *line)
}

#[cfg(test)]
mod tests;
