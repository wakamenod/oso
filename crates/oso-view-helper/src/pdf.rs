//! The PDF role's answers (ADR 0231, steps 5 and 6): a PDF's pages, their sizes, its outline,
//! its labels and its pages' text, through `oso_platform::pdf`, inside the fonts sandbox. The PDF read for a request is
//! kept for the next while its file is the same, so that turning pages reads it once; a request
//! for any other file lets go of it first.
//!
//! Must not depend on: `serve`, or the picture role's `decode` and decoders; it answers one
//! request and knows nothing of the channel.
//!
//! - Only a file whose first KiB holds `%PDF-` is given to the system to read; anything else is
//!   no format this role knows.
//! - The descriptor oso passed is all it reads: never a path. One that could write is refused.
//! - A page is drawn at the size that fits the box asked, up or down, in whole pixels.

use std::fs::File;
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileExt;

use oso_platform::pdf::{self as platform, Document, OutlineItem, Unopened};
use oso_view::limits::{
    self, MAX_OUTLINE, MAX_OUTLINE_DEPTH, MAX_PAGE_TEXT, MAX_PAGES, MAX_PDF_FILE,
};
use oso_view::message::{self, CharBox, Format, OutlineEntry, PageText, Refusal, Reply, Request};

use crate::file::{self, Identity};
use crate::sniff;

/// A PDF read, and the file it was read from.
pub(crate) struct Open {
    identity: Identity,
    document: Document,
}

/// Loads what PDFs need, on a blank PDF made in code, before the sandbox.
pub(crate) fn warm_up() {
    oso_platform::pdf::warm_up();
}

/// The answer to `request`, about the PDF `fd` holds, with what goes in the mapping written at
/// the start of `out`. The PDF `open` is used while it is this file's, and one read anew is kept
/// in its place.
pub(crate) fn answer(
    request: Request,
    fd: OwnedFd,
    out: &mut [u8],
    open: &mut Option<Open>,
) -> Reply {
    let Some(id) = request.id() else {
        return Reply::Failed { id: 0 };
    };
    let document = match document(fd, open) {
        Ok(document) => document,
        Err(reply) => return reply(id),
    };
    let count = u32::try_from(document.page_count()).unwrap_or(u32::MAX);
    match request {
        Request::Hello { .. } => Reply::Failed { id },
        Request::Probe { .. } => match document.page_size(0) {
            Some(size) => Reply::Info {
                id,
                format: Format::Pdf,
                width: points(size.width),
                height: points(size.height),
                frames: count,
                orientation: 1,
            },
            None => Reply::Failed { id },
        },
        Request::Page { page, .. } => match document.page_size(page as usize) {
            Some(size) => Reply::Page {
                id,
                page,
                width: points(size.width),
                height: points(size.height),
                turns: size.turns,
            },
            None => no_page(id, page, count),
        },
        Request::Decode {
            max_width,
            max_height,
            frame: page,
            ..
        } => draw(document, (id, page, count), (max_width, max_height), out),
        Request::Outline { .. } => {
            let items = document.outline(MAX_OUTLINE as usize, MAX_OUTLINE_DEPTH);
            let entries: Vec<OutlineEntry> = items.into_iter().map(entry).collect();
            let (len, count) = message::write_outline(&entries, out);
            Reply::Listed { id, len, count }
        }
        Request::Labels { .. } => {
            let labels = document.labels(MAX_PAGES as usize);
            let (len, count) = message::write_labels(&labels, out);
            Reply::Listed { id, len, count }
        }
        Request::Text { page, .. } => match document.text(page as usize, MAX_PAGE_TEXT as usize) {
            Some(text) => match message::write_text(&page_text(text), out) {
                Some((len, characters)) => Reply::Listed {
                    id,
                    len,
                    count: characters,
                },
                None => Reply::Failed { id },
            },
            None => no_page(id, page, count),
        },
    }
}

/// The reply that says why a request for this file has no answer, given its id.
type Refuse = fn(u64) -> Reply;

/// The PDF `fd` holds: `open`'s, if it is this file's, or read anew and kept there.
fn document(fd: OwnedFd, open: &mut Option<Open>) -> Result<&mut Document, Refuse> {
    let file = File::from(fd);
    let identity = file::identity(&file);
    if open
        .as_ref()
        .is_some_and(|open| Some(open.identity) != identity)
    {
        *open = None;
    }
    if open.is_none() {
        let mut head = [0u8; 1024];
        let read = file.read_at(&mut head, 0).map_err(|_| failed as Refuse)?;
        if !sniff::is_pdf(&head[..read]) {
            return Err(|id| refused(id, Refusal::Unknown));
        }
        let document = Document::open(file.into(), MAX_PDF_FILE).map_err(why)?;
        match document.page_count() {
            0 => return Err(failed),
            count if count > MAX_PAGES as usize => {
                return Err(|id| refused(id, Refusal::TooManyPages));
            }
            _ => {}
        }
        // A file that cannot be looked at is read for this request alone.
        let identity = identity.ok_or(failed as Refuse)?;
        *open = Some(Open { identity, document });
    }
    open.as_mut().map(|open| &mut open.document).ok_or(failed)
}

/// Page `page` drawn to fit `max_width` × `max_height` into the start of `out`.
fn draw(
    document: &Document,
    (id, page, count): (u64, u32, u32),
    (max_width, max_height): (u32, u32),
    out: &mut [u8],
) -> Reply {
    let Some(size) = document.page_size(page as usize) else {
        return no_page(id, page, count);
    };
    let (width, height) = limits::fit_page(
        points(size.width),
        points(size.height),
        max_width,
        max_height,
    );
    let Some(out) = limits::rgba_len(width, height).and_then(|len| out.get_mut(..len)) else {
        return refused(id, Refusal::Memory);
    };
    // Opaque on white: straight and premultiplied are the same.
    match document.draw_into(page as usize, width, height, out) {
        Some(()) => Reply::Pixels {
            id,
            width,
            height,
            frame: page,
            delay_ms: 0,
        },
        None => Reply::Failed { id },
    }
}

/// The reply when `page` has no size: past the last, or broken.
fn no_page(id: u64, page: u32, count: u32) -> Reply {
    if page >= count {
        refused(id, Refusal::NoFrame)
    } else {
        Reply::Failed { id }
    }
}

/// A size in points as whole points, at least 1.
fn points(value: f64) -> u32 {
    // `as` saturates, and makes NaN 0, which `max` makes 1.
    (value.round() as u32).max(1)
}

fn entry(item: OutlineItem) -> OutlineEntry {
    OutlineEntry {
        depth: item.depth,
        page: item.page,
        title: item.title,
    }
}

fn page_text(text: platform::PageText) -> PageText {
    let boxes = text
        .boxes
        .into_iter()
        .map(|[left, top, right, bottom]| CharBox::from_fractions(left, top, right, bottom));
    PageText {
        text: text.text,
        boxes: boxes.collect(),
        cut: text.cut,
    }
}

fn why(unopened: Unopened) -> Refuse {
    match unopened {
        Unopened::TooLarge => |id| refused(id, Refusal::FileTooLarge),
        Unopened::Locked => |id| refused(id, Refusal::Locked),
        // A descriptor that could write is oso's mistake, not the file's: no answer.
        Unopened::NotReadOnly | Unopened::Failed => failed,
    }
}

const fn refused(id: u64, refusal: Refusal) -> Reply {
    Reply::Refused { id, refusal }
}

const fn failed(id: u64) -> Reply {
    Reply::Failed { id }
}
