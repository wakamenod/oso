//! Where a window's view of a PDF is, kept to show again (ADR 0231, step 5c-2): a mark, the page,
//! fit and scroll a buffer's register keeps, as pdf-tools' `pdf-view-position-to-register` does;
//! and a place, the page, fit and turn a file's saved place keeps, as saveplace-pdf-view does.
//!
//! Must not depend on: the host, the viewer or the frame; the host keeps the registers and the
//! saved places.

use super::{Fit, PdfView};

/// The page, fit and scroll a register keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app::images) struct Mark {
    page: u32,
    fit: Fit,
    scroll: (u32, u32),
}

/// The page, from 0, the fit and the quarter turns a file's saved place keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app::images) struct Place {
    pub(in crate::app::images) page: u32,
    pub(in crate::app::images) fit: Fit,
    pub(in crate::app::images) turns: u8,
}

impl PdfView {
    /// Where it is, for a register.
    pub(in crate::app::images) fn mark(&self) -> Mark {
        Mark {
            page: self.page,
            fit: self.fit,
            scroll: self.scrolled(),
        }
    }

    /// Shows what `mark` kept, or says there is no such page; nothing before its pages are
    /// counted.
    pub(in crate::app::images) fn jump(&mut self, mark: Mark) -> Result<(), String> {
        let Some(pages) = self.pages else {
            return Ok(());
        };
        if mark.page >= pages {
            return Err(format!("No such page: {}", u64::from(mark.page) + 1));
        }
        self.show_page(mark.page);
        self.fit = mark.fit;
        self.scroll = mark.scroll;
        self.urgent = true;
        self.history.push(mark.page);
        Ok(())
    }

    /// How it shows its PDF, for the file's saved place, once its pages are counted.
    pub(in crate::app::images) fn place(&self) -> Option<Place> {
        self.pages?;
        Some(Place {
            page: self.page,
            fit: self.fit,
            turns: self.turns,
        })
    }

    /// Whether it may still take its file's saved place: it has not counted its pages, nor
    /// taken or given up one.
    pub(in crate::app::images) const fn unplaced(&self) -> bool {
        !self.placed && self.pages.is_none()
    }

    /// Takes `place`, if any, its file's saved place, before its pages are counted, which bring
    /// the page within them; and takes no other after.
    pub(in crate::app::images) fn take_place(&mut self, place: Option<Place>) {
        self.placed = true;
        if let Some(place) = place.filter(|_| self.pages.is_none()) {
            self.page = place.page;
            self.fit = place.fit;
            self.turns = place.turns % 4;
        }
    }
}
