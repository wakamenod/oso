//! One window's view of one PDF buffer (ADR 0231, step 5b): which page it shows, what it asks of
//! the view helper's PDF role next, the page or the line it shows, its modeline's `P3/12`, and
//! the line that says why an answer gave no page.
//!
//! Must not depend on: the opener's thread, the viewer or the frame; a view only takes answers
//! in and says what to ask.
//!
//! - It probes its file first, for its page count, then asks for its page fitted to the
//!   window's text area in device pixels, up or down, as pdf-tools' `fit-page` with
//!   `pdf-view-use-scaling` draws it. The helper keeps the page's shape within that box.
//! - A window whose size changed asks again once it has kept its new size for a second, as
//!   image-mode's views do.

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::window::WindowId;
use oso_render::{PaneImage, Shown};
use oso_view::client::{Answer, Ask, Unavailable};
use oso_view::limits::MAX_PAGES;
use oso_view::message::Refusal;

use super::super::draw::ImageShows;
use super::view::{REFIT_AFTER, VIEW_IDS};

/// One window's view of one PDF buffer.
pub(super) struct PdfView {
    pub(super) window: WindowId,
    pub(super) buffer: BufferId,
    /// Its requests' slot, which also names its page's picture to the renderer.
    pub(super) slot: u64,
    /// The buffer's revision its file was probed at.
    pub(super) revision: u64,
    /// How many pages the PDF has, once probed.
    pub(super) pages: Option<u32>,
    /// Its first page's size in points, as it shows, once probed.
    pub(super) first: Option<(u32, u32)>,
    /// The page it shows, from 0.
    pub(super) page: u32,
    /// A request is out and not answered yet.
    pub(super) waiting: bool,
    /// The box and page its picture was asked for, by which the cache keeps it.
    pub(super) asked: Option<((u32, u32), u32)>,
    /// The window's text area in device pixels, as last seen, and since when.
    area: ((u32, u32), Instant),
    pub(super) picture: Option<PaneImage>,
    /// Why there is no page: nothing more is asked until the buffer loads again.
    pub(super) stopped: Option<String>,
    /// Shown in the frame being made.
    pub(super) seen: bool,
}

impl PdfView {
    pub(super) fn new(window: WindowId, buffer: BufferId, slot: u64, revision: u64) -> Self {
        Self {
            window,
            buffer,
            slot,
            revision,
            pages: None,
            first: None,
            page: 0,
            waiting: false,
            asked: None,
            area: ((0, 0), Instant::now()),
            picture: None,
            stopped: None,
            seen: false,
        }
    }

    /// What its window's modeline says after its mode: `P3/12`, once the pages are counted.
    pub(super) fn note(&self) -> String {
        self.pages
            .map(|pages| format!("P{}/{pages}", self.page + 1))
            .unwrap_or_default()
    }

    /// What its window shows now: its page from the top left, at the size the helper drew it.
    pub(super) fn shows(&self) -> ImageShows {
        if let Some(picture) = &self.picture {
            let shown = Shown {
                width: picture.width,
                height: picture.height,
                scroll: (0, 0),
                turns: 0,
                flipped: false,
            };
            ImageShows::Picture(picture.clone(), shown)
        } else if let Some(line) = &self.stopped {
            ImageShows::Line(line.clone())
        } else {
            ImageShows::Line("Drawing the page…".into())
        }
    }

    /// Takes in its answer; pixels become its page's picture at `version`, which the cache gave
    /// those pixels and no others.
    pub(super) fn answered(&mut self, answer: Answer, version: u64) {
        self.waiting = false;
        match answer {
            Answer::Info {
                width,
                height,
                frames,
                ..
            } => {
                self.pages = Some(frames);
                self.first = Some((width, height));
                self.page = self.page.min(frames.saturating_sub(1));
            }
            Answer::Pixels {
                width,
                height,
                rgba,
                ..
            } => {
                self.picture = Some(PaneImage {
                    id: VIEW_IDS | self.slot,
                    version,
                    keep: true,
                    width,
                    height,
                    pixels: rgba,
                });
            }
            other => self.stopped = Some(why(&other)),
        }
    }

    /// What to ask now for its window's text area of `area` device pixels, if anything.
    pub(super) fn next_ask(&mut self, area: (u32, u32), now: Instant) -> Option<Ask> {
        if area != self.area.0 {
            self.area = (area, now);
        }
        if self.waiting || self.stopped.is_some() || area.0 == 0 || area.1 == 0 {
            return None;
        }
        if self.pages.is_none() {
            self.waiting = true;
            return Some(Ask::Probe);
        }
        let settled = now.duration_since(self.area.1) >= REFIT_AFTER;
        let wanted = match self.asked {
            None => true,
            // Another page is asked for at once, at the size that fits now.
            Some((asked, page)) => page != self.page || (asked != area && settled),
        };
        if !wanted {
            return None;
        }
        self.asked = Some((area, self.page));
        self.waiting = true;
        Some(Ask::Decode {
            max_width: area.0,
            max_height: area.1,
            frame: self.page,
        })
    }

    /// When it asks again to fit its window's new size, if it waits for that.
    pub(super) fn refit_at(&self) -> Option<Instant> {
        let refits = self.stopped.is_none()
            && self
                .asked
                .is_some_and(|(asked, _)| asked != self.area.0 && self.area.0.0 > 0);
        refits.then_some(self.area.1 + REFIT_AFTER)
    }
}

/// The one line that says why an answer gave no page.
pub(super) fn why(answer: &Answer) -> String {
    match answer {
        Answer::Refused(Refusal::Locked) => "The PDF needs a password: it is not shown.".into(),
        Answer::Refused(Refusal::TooManyPages) => {
            format!("The PDF has too many pages to show: {MAX_PAGES} at most.")
        }
        Answer::Refused(Refusal::FileTooLarge) => "The file is too large to show as a PDF.".into(),
        Answer::Refused(Refusal::Unknown) => "The file is not a PDF that is shown here.".into(),
        Answer::Refused(Refusal::NoFrame) => "The PDF has no such page.".into(),
        Answer::Refused(Refusal::Memory) | Answer::TooMuchMemory => {
            "Drawing the page would take too much memory.".into()
        }
        Answer::TimedOut => "Drawing the page took too long.".into(),
        Answer::Unavailable(unavailable) => unavailable_line(*unavailable).into(),
        Answer::Failed
        | Answer::Info { .. }
        | Answer::Pixels { .. }
        | Answer::Page { .. }
        | Answer::Outline(_)
        | Answer::Labels(_)
        | Answer::Refused(Refusal::TooLarge { .. }) => {
            "The PDF could not be read: the file is damaged or cut short.".into()
        }
    }
}

fn unavailable_line(unavailable: Unavailable) -> &'static str {
    match unavailable {
        Unavailable::NoSandbox => "PDFs are not shown: the view helper has no sandbox here.",
        Unavailable::Mismatch => "Restart oso: its PDF helper is from another build.",
        Unavailable::NotStarted => "PDFs are not shown: the view helper did not start.",
        Unavailable::Broken => "PDFs are not shown: the view helper keeps failing.",
    }
}

#[cfg(test)]
mod tests;
