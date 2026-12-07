//! One window's view of one PDF buffer (ADR 0231, step 5b): which page it shows and how it fits
//! it, what it asks of the view helper's PDF role next, the page or the line it shows, its
//! modeline's `P3/12`, and the line that says why an answer gave no page.
//!
//! Must not depend on: the opener's thread, the viewer or the frame; a view only takes answers
//! in and says what to ask.
//!
//! - It probes its file first, for its page count, then asks the size of the page it shows, then
//!   the page drawn in the box its fit gives (`fit`): fitted to the window's text area in device
//!   pixels at first, as pdf-tools' `fit-page` with `pdf-view-use-scaling` draws it.
//! - A key that changed its page or fit asks at once. A window whose size changed asks again
//!   once it has kept its new size for a second, as image-mode's views do; a scale set by `+`
//!   or `-` does not follow the window.
//! - Past the first or the last page, a key says so and changes nothing, as pdf-tools does.
//! - The pages before and after the one shown are drawn ahead into the cache (`ahead`).
//! - Its page scrolls within the window, and at its edge `SPC`, `DEL`, `C-n` and `C-p` go on to
//!   the next or the previous page (`scroll`, step 5c). `R` turns the pages of its buffer in
//!   every window, as pdf-tools' rotation is the buffer's; the helper draws a page upright, in
//!   the box its fit gives turned, and the renderer turns it.
//! - It keeps its window's history of pages (`history`), and gives and takes what a register
//!   and its file's saved place keep (`marks`, step 5c-2).
//! - It asks for its PDF's outline or page labels when the host wants them, once nothing of its
//!   page is to ask, and hands the answer back as is (step 5d): the host keeps them by buffer.
//!   So it asks for a page's text a search wants (step 6b), and shows the page and the part of
//!   it a search found (`found`).

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::editor::{ImageScroll, PdfChange};
use oso_core::window::WindowId;
use oso_render::{PaneImage, Shown};
use oso_view::client::{Answer, Ask, Unavailable};
use oso_view::limits::MAX_PAGES;
use oso_view::message::Refusal;

use super::super::draw::ImageShows;
use super::view::{REFIT_AFTER, VIEW_IDS};

mod ahead;
mod fit;
mod found;
mod history;
mod marks;
mod scroll;

pub(super) use ahead::Ahead;
pub(super) use fit::Fit;
pub(super) use marks::{Mark, Place};

use history::History;

/// The most page sizes a view keeps; past it they are read again.
const MAX_SIZES: usize = 256;

/// A list the helper reads of a PDF (step 5d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum List {
    /// Its outline, as `o` lists it.
    Outline,
    /// Its pages' labels, as `M-g l` completes them.
    Labels,
    /// A page's text, from 0, as a search reads it (step 6b).
    Text(u32),
}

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
    /// The sizes in points, as they show, of the pages read, by page.
    sizes: Vec<(u32, (u32, u32))>,
    /// The page it shows, from 0.
    pub(super) page: u32,
    /// How it fits its page.
    pub(super) fit: Fit,
    /// A request is out and not answered yet.
    pub(super) waiting: bool,
    /// The box and page its picture was asked for, by which the cache keeps it.
    pub(super) asked: Option<((u32, u32), u32)>,
    /// A key changed its page or fit: it asks at once, not once the window's size settled.
    urgent: bool,
    /// The window's text area in device pixels, as last seen, and since when.
    area: ((u32, u32), Instant),
    pub(super) picture: Option<PaneImage>,
    /// Why there is no page: nothing more is asked until the buffer loads again.
    pub(super) stopped: Option<String>,
    /// Shown in the frame being made.
    pub(super) seen: bool,
    /// The pages drawn ahead.
    pub(super) ahead: Ahead,
    /// How far its page is scrolled, in device pixels, as it shows; `u32::MAX` down for its
    /// bottom, once drawn.
    scroll: (u32, u32),
    /// How many quarters clockwise its pages are turned.
    pub(super) turns: u8,
    /// The box and page its picture was drawn for.
    drawn: Option<((u32, u32), u32)>,
    /// The pages it showed.
    history: History,
    /// It took its file's saved place, or gave up waiting for it.
    placed: bool,
    /// The list the host wants it to ask for next (step 5d).
    pub(super) wants: Option<List>,
    /// The list its request out asks for, whose answer goes to the host.
    pub(super) listing: Option<List>,
}

impl PdfView {
    /// A view whose requests use `slot`, and its drawing ahead `slot + 1`.
    pub(super) fn new(window: WindowId, buffer: BufferId, slot: u64, revision: u64) -> Self {
        Self {
            window,
            buffer,
            slot,
            revision,
            pages: None,
            sizes: Vec::new(),
            page: 0,
            fit: Fit::Page,
            waiting: false,
            asked: None,
            urgent: false,
            area: ((0, 0), Instant::now()),
            picture: None,
            stopped: None,
            seen: false,
            ahead: Ahead::new(slot + 1),
            scroll: (0, 0),
            turns: 0,
            drawn: None,
            history: History::default(),
            placed: false,
            wants: None,
            listing: None,
        }
    }

    /// It started again for its file's new revision, keeping the page, the fit, the turn and
    /// the scroll of `old`, as pdf-tools keeps them on a revert; the page comes within the new
    /// count once probed.
    pub(super) fn carrying(mut self, old: &Self) -> Self {
        self.page = old.page;
        self.fit = old.fit;
        self.turns = old.turns;
        self.scroll = old.scroll;
        self.placed = true;
        self
    }

    /// What its window's modeline says in place of a position: `P3/12`, once counted.
    pub(super) fn note(&self) -> String {
        self.pages
            .map(|pages| format!("P{}/{pages}", self.page + 1))
            .unwrap_or_default()
    }

    /// The size in points of `page`, as it shows, if read.
    fn size(&self, page: u32) -> Option<(u32, u32)> {
        self.sizes
            .iter()
            .find(|(each, _)| *each == page)
            .map(|(_, size)| *size)
    }

    fn keep_size(&mut self, page: u32, size: (u32, u32)) {
        if self.sizes.len() >= MAX_SIZES {
            self.sizes.clear();
        }
        self.sizes.retain(|(each, _)| *each != page);
        self.sizes.push((page, size));
    }

    /// The box the helper draws a page of `size` points in for a text area of `area`: the one
    /// its fit gives the page as turned, turned back, as the helper draws upright.
    fn boxed(&self, size: Option<(u32, u32)>, area: (u32, u32)) -> Option<(u32, u32)> {
        let turned = |size| fit::turned(size, self.turns);
        self.fit.boxed(size.map(turned), area).map(turned)
    }

    /// What its window shows now: its page, turned, scrolled within it, centred across where
    /// narrower than the window's text area, at the size the helper drew it.
    pub(super) fn shows(&self) -> ImageShows {
        if let Some(picture) = &self.picture {
            let size = fit::turned((picture.width, picture.height), self.turns);
            let shown = Shown {
                width: size.0,
                height: size.1,
                scroll: self.scrolled(),
                turns: self.turns,
                flipped: false,
                inset: fit::inset(size, self.area.0),
            };
            ImageShows::Picture(picture.clone(), shown, Vec::new(), None)
        } else if let Some(line) = &self.stopped {
            ImageShows::Line(line.clone())
        } else {
            ImageShows::Line("Drawing the page…".into())
        }
    }

    /// Makes `change` to its page, its fit, its turn or its scroll, where a line is `cell`'s
    /// height and a column its width, or says why not. Nothing changes before its pages are
    /// counted, but its turn.
    pub(super) fn change(&mut self, change: PdfChange, cell: (u32, u32)) -> Result<(), String> {
        if let PdfChange::Rotate(quarters) = change {
            self.turns = fit::turn(self.turns, quarters);
            self.urgent = true;
            return Ok(());
        }
        let Some(pages) = self.pages else {
            return Ok(());
        };
        let last = pages.saturating_sub(1);
        let before = self.page;
        match change {
            PdfChange::Next(steps) => {
                let to = i64::from(self.page).saturating_add(steps);
                if to > i64::from(last) {
                    return Err("Last page".into());
                }
                self.show_page(u32::try_from(to).map_err(|_| "First page".to_owned())?);
            }
            PdfChange::First => self.show_page(0),
            PdfChange::Last => self.show_page(last),
            PdfChange::Goto(number) => {
                let page = u32::try_from(number)
                    .ok()
                    .filter(|number| (1..=pages).contains(number))
                    .ok_or_else(|| format!("No such page: {number}"))?;
                self.show_page(page - 1);
            }
            PdfChange::Zoom(factor) => {
                let Some(size) = self.size(self.page) else {
                    return Ok(());
                };
                let turned = fit::turned(size, self.turns);
                let Some(scale) = fit::scale_in(self.fit, turned, self.area.0) else {
                    return Ok(());
                };
                self.fit = Fit::Scale(fit::zoomed(scale, size, factor)?);
            }
            PdfChange::Reset | PdfChange::FitPage => self.fit = Fit::Page,
            PdfChange::FitWidth => self.fit = Fit::Width,
            PdfChange::FitHeight => self.fit = Fit::Height,
            // Scrolling within the page asks nothing.
            PdfChange::Scroll(by) => {
                self.scroll_by(by, cell);
                return Ok(());
            }
            PdfChange::ScrollOrPage(by) => self.scroll_or_page(by, cell, true)?,
            PdfChange::LineOrPage(lines) => {
                self.scroll_or_page(ImageScroll::Lines(lines), cell, false)?;
            }
            PdfChange::Back(steps) => match self.history.back(steps)? {
                Some(page) if page < pages => self.show_page(page),
                Some(page) => return Err(format!("No such page: {}", u64::from(page) + 1)),
                None => {}
            },
            // The host keeps the registers, the outline and the search.
            PdfChange::Rotate(_)
            | PdfChange::ToRegister(_)
            | PdfChange::JumpToRegister(_)
            | PdfChange::Outline(_)
            | PdfChange::Search(_)
            | PdfChange::Occur(_)
            | PdfChange::OpenExternally
            | PdfChange::Recolour(_) => {}
        }
        if self.page != before {
            self.history.push(self.page);
        }
        self.urgent = true;
        Ok(())
    }

    /// Shows `page` from its top, scrolled across as it was, as pdf-tools' `pdf-view-goto-page`.
    fn show_page(&mut self, page: u32) {
        self.page = page;
        self.scroll.1 = 0;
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
                self.keep_size(0, (width, height));
                self.page = self.page.min(frames.saturating_sub(1));
                self.history.start(self.page);
            }
            Answer::Page {
                page,
                width,
                height,
                ..
            } => self.keep_size(page, (width, height)),
            Answer::Pixels {
                width,
                height,
                rgba,
                frame,
                ..
            } => {
                let own = frame == self.page;
                self.drawn = self.asked;
                self.picture = Some(PaneImage {
                    id: VIEW_IDS | self.slot,
                    version,
                    keep: true,
                    width,
                    height,
                    pixels: rgba,
                });
                // Its scroll within its own page, its bottom among it, once that page shows.
                if own {
                    self.scroll = self.scrolled();
                }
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
        let Some(size) = self.size(self.page) else {
            self.waiting = true;
            return Some(Ask::Page { page: self.page });
        };
        let boxed = self.boxed(Some(size), area)?;
        let settled = self.urgent
            || !self.fit.follows_window()
            || now.duration_since(self.area.1) >= REFIT_AFTER;
        let wanted = match self.asked {
            None => true,
            // Another page is asked for at once, at the size that fits now.
            Some((asked, page)) => page != self.page || (asked != boxed && settled),
        };
        if !wanted {
            return self.ask_list();
        }
        self.asked = Some((boxed, self.page));
        self.urgent = false;
        self.waiting = true;
        Some(Ask::Decode {
            max_width: boxed.0,
            max_height: boxed.1,
            frame: self.page,
        })
    }

    /// The list the host wants of it, asked once its page needs nothing.
    fn ask_list(&mut self) -> Option<Ask> {
        let list = self.wants.take()?;
        self.listing = Some(list);
        self.waiting = true;
        Some(match list {
            List::Outline => Ask::Outline,
            List::Labels => Ask::Labels,
            List::Text(page) => Ask::Text { page },
        })
    }

    /// When it asks again to fit its window's new size, if it waits for that.
    pub(super) fn refit_at(&self) -> Option<Instant> {
        let (asked, page) = self.asked?;
        let boxed = self.boxed(self.size(page), self.area.0);
        let refits = self.stopped.is_none()
            && self.fit.follows_window()
            && self.area.0.0 > 0
            && boxed.is_some_and(|boxed| boxed != asked);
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
        | Answer::Text(_)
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
