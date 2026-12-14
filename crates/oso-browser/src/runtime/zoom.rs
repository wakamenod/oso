//! A page's zoom (ADR 0313, F5): Chromium's zoom level, where 0.0 is 100% and each level is a
//! factor of 1.2, through the page's host.
//!
//! Must not depend on: `crate`, the root, which only wires.

use super::Cef;
use crate::handlers::PageId;

impl Cef {
    /// `page`'s zoom level, 0.0 being 100%, if it is open.
    pub fn zoom_level(&self, page: PageId) -> Option<f64> {
        let mut level = None;
        self.with_host(page, |host| {
            // SAFETY: a host CEF gave with a reference `with_host` holds, on the main thread,
            // which is CEF's UI thread.
            if let Some(get) = unsafe { (*host).get_zoom_level } {
                // SAFETY: as above.
                level = Some(unsafe { get(host) }).filter(|level| level.is_finite());
            }
        });
        level
    }

    /// Sets `page`'s zoom level, 0.0 being 100%; on CEF's UI thread it applies at once.
    pub fn set_zoom(&self, page: PageId, level: f64) {
        if !level.is_finite() {
            return;
        }
        self.with_host(page, |host| {
            // SAFETY: a host CEF gave with a reference `with_host` holds, on the main thread,
            // which is CEF's UI thread.
            if let Some(set) = unsafe { (*host).set_zoom_level } {
                // SAFETY: as above; the level is a plain number.
                unsafe { set(host, level) };
            }
        });
    }
}
