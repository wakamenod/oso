//! Scrolling a PDF's page within its window (ADR 0231, step 5c), as pdf-view-mode does over
//! image-mode's scrolling: by lines of text, columns, or a window less two lines, never past the
//! page's edges; and at an edge, `SPC`, `DEL`, `C-n` and `C-p` go on to the next page from its
//! top or the previous one from its bottom, scrolled across as before, as pdf-tools' continuous
//! scrolling does. After a key that changed the fit or the turn, a scroll goes by the size the
//! page will be drawn at, from its points, until the helper draws it: a `SPC` right after `W`
//! scrolls the page fitted to the width, not the next page in place of the whole page shown.
//!
//! Must not depend on: the host, the viewer or the frame; a scroll is arithmetic over the page
//! drawn and the window's text area.

use oso_core::editor::ImageScroll;

use super::{PdfView, fit};

impl PdfView {
    /// The most it scrolls each way: as much as the page drawn, as turned, passes the window's
    /// text area.
    pub(super) fn most_scroll(&self) -> (u32, u32) {
        let Some((width, height)) = self.bounds() else {
            return (0, 0);
        };
        let area = self.area.0;
        (width.saturating_sub(area.0), height.saturating_sub(area.1))
    }

    /// The size its page shows at, turned, once drawn.
    pub(in crate::app::images) fn shown_size(&self) -> Option<(u32, u32)> {
        let picture = self.picture.as_ref()?;
        Some(fit::turned((picture.width, picture.height), self.turns))
    }

    /// The size its page scrolls within, turned: the picture's, if drawn for the box and page
    /// it shows now, or else the size the helper will draw it at, once its points are read.
    pub(super) fn bounds(&self) -> Option<(u32, u32)> {
        let size = self.size(self.page);
        let now = self
            .boxed(size, self.area.0)
            .map(|boxed| (boxed, self.page));
        if self.drawn.is_some() && self.drawn == now {
            return self.shown_size();
        }
        let points = size.map(|size| fit::turned(size, self.turns));
        let scale = points.and_then(|points| fit::scale_in(self.fit, points, self.area.0));
        match (points, scale) {
            (Some((width, height)), Some(scale)) => {
                Some((fit::at(width, scale), fit::at(height, scale)))
            }
            _ => self.shown_size(),
        }
    }

    /// How far its page is scrolled, within it.
    pub(in crate::app::images) fn scrolled(&self) -> (u32, u32) {
        let most = self.most_scroll();
        (self.scroll.0.min(most.0), self.scroll.1.min(most.1))
    }

    /// Scrolls its page by `by`, a line `cell`'s height and a column its width, and says whether
    /// it moved.
    pub(super) fn scroll_by(&mut self, by: ImageScroll, cell: (u32, u32)) -> bool {
        let before = self.scrolled();
        let most = self.most_scroll();
        let (cell_width, cell_height) = (i64::from(cell.0), i64::from(cell.1));
        // A window less two lines, as Emacs's `next-screen-context-lines`, but at least a line.
        let screen = (i64::from(self.area.0.1) - 2 * cell_height).max(cell_height);
        let step = |at: u32, step: i64, most: u32| {
            let at = i64::from(at).saturating_add(step).clamp(0, i64::from(most));
            u32::try_from(at).unwrap_or(most)
        };
        let (x, y) = before;
        let after = match by {
            ImageScroll::Lines(lines) => (x, step(y, lines.saturating_mul(cell_height), most.1)),
            ImageScroll::Columns(columns) => {
                (step(x, columns.saturating_mul(cell_width), most.0), y)
            }
            ImageScroll::Screens(screens) => (x, step(y, screens.saturating_mul(screen), most.1)),
            ImageScroll::Left => (0, y),
            ImageScroll::Right => (most.0, y),
            ImageScroll::Top => (0, 0),
            ImageScroll::Bottom => most,
        };
        self.scroll = after;
        after != before
    }

    /// Scrolls its page down or up by `by`, lines or windows; where it cannot, at the page's
    /// edge, shows the next page from its top or the previous one from its bottom. Past the last
    /// or the first page it stays, and says so if `loud`. Nothing changes before a page shows.
    pub(super) fn scroll_or_page(
        &mut self,
        by: ImageScroll,
        cell: (u32, u32),
        loud: bool,
    ) -> Result<(), String> {
        let (ImageScroll::Lines(toward) | ImageScroll::Screens(toward)) = by else {
            self.scroll_by(by, cell);
            return Ok(());
        };
        if toward == 0 || self.picture.is_none() || self.scroll_by(by, cell) {
            return Ok(());
        }
        let pages = self.pages.unwrap_or(1);
        if toward > 0 {
            if self.page.saturating_add(1) >= pages {
                return if loud {
                    Err("Last page".into())
                } else {
                    Ok(())
                };
            }
            self.page += 1;
            self.scroll.1 = 0;
        } else {
            if self.page == 0 {
                return if loud {
                    Err("First page".into())
                } else {
                    Ok(())
                };
            }
            self.page -= 1;
            // Its bottom, which the page's own picture sets once drawn.
            self.scroll.1 = u32::MAX;
        }
        Ok(())
    }
}
