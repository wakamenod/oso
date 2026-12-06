//! Drawing ahead the pages before and after the one a PDF's view shows (ADR 0231, step 5b-2),
//! as pdf-tools' cache prefetches them: once its page is drawn and its box settled, the next
//! page and then the previous one are asked for at the same fit, one at a time, on a slot of
//! their own, into the cache only, so that `n` and `p` show them with no request. A page the
//! cache holds is not asked again; one the helper could not draw is not asked again either.
//!
//! Must not depend on: the opener's thread, the viewer, the frame or the cache; the host says
//! what the cache holds and keeps the pixels.

use std::sync::Arc;

use oso_view::client::{Answer, Ask};

use super::PdfView;

/// The most pages a view remembers it could not draw ahead.
const MAX_FAILED: usize = 16;

/// A view's drawing ahead.
pub(in crate::app::images) struct Ahead {
    /// Its requests' slot.
    pub(in crate::app::images) slot: u64,
    /// The page whose request is out, not answered yet.
    waiting: Option<u32>,
    /// The box and page of the pixels it asked for last, by which the cache keeps them.
    asked: Option<((u32, u32), u32)>,
    /// Pages the helper could not draw.
    failed: Vec<u32>,
}

/// Pixels drawn ahead, for the cache: the box and page asked, the size drawn, and the pixels.
pub(in crate::app::images) type Drawn = (((u32, u32), u32), (u32, u32), Arc<[u8]>);

impl Ahead {
    pub(super) const fn new(slot: u64) -> Self {
        Self {
            slot,
            waiting: None,
            asked: None,
            failed: Vec::new(),
        }
    }
}

impl PdfView {
    /// What to ask ahead now, if anything: once its own page is drawn at the box it asked and
    /// no refit is due, the next page, then the previous one, that `holds` (the cache, by box
    /// and page) lacks; first its size, where its fit needs it.
    pub(in crate::app::images) fn next_ahead(
        &mut self,
        holds: impl Fn((u32, u32), u32) -> bool,
    ) -> Option<Ask> {
        let pages = self.pages?;
        let (_, shown) = self.asked?;
        if self.ahead.waiting.is_some()
            || self.waiting
            || self.stopped.is_some()
            || self.picture.is_none()
            || shown != self.page
            || self.refit_at().is_some()
        {
            return None;
        }
        let around = [self.page.checked_add(1), self.page.checked_sub(1)];
        for page in around.into_iter().flatten() {
            if page >= pages || self.ahead.failed.contains(&page) {
                continue;
            }
            let size = self.size(page);
            let Some(boxed) = self.fit.boxed(size, self.area.0) else {
                self.ahead.waiting = Some(page);
                return Some(Ask::Page { page });
            };
            if holds(boxed, page) {
                continue;
            }
            self.ahead.waiting = Some(page);
            self.ahead.asked = Some((boxed, page));
            return Some(Ask::Decode {
                max_width: boxed.0,
                max_height: boxed.1,
                frame: page,
            });
        }
        None
    }

    /// Takes in the answer to a request it made ahead: a page's size it keeps; pixels it gives
    /// back for the cache. A page the helper could not draw is not asked again.
    pub(in crate::app::images) fn answered_ahead(&mut self, answer: Answer) -> Option<Drawn> {
        let page = self.ahead.waiting.take()?;
        match answer {
            Answer::Page {
                page,
                width,
                height,
                ..
            } => {
                self.keep_size(page, (width, height));
                None
            }
            Answer::Pixels {
                width,
                height,
                rgba,
                ..
            } => self.ahead.asked.map(|asked| (asked, (width, height), rgba)),
            _ => {
                if self.ahead.failed.len() >= MAX_FAILED {
                    self.ahead.failed.clear();
                }
                self.ahead.failed.push(page);
                None
            }
        }
    }
}
