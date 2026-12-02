//! Moving a page (ADR 0206, B4a): back and forward in its history, loading again, loading an
//! address in its main frame, and stopping a load.
//!
//! Must not depend on: `crate`, the root, which only wires.

use super::Cef;
use crate::handlers::{PageId, give_back};
use crate::strings::CefText;

impl Cef {
    /// Goes back in `page`'s history, if it can.
    pub fn go_back(&self, page: PageId) {
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            if let Some(go) = unsafe { (*browser).go_back } {
                // SAFETY: as above.
                unsafe { go(browser) };
            }
        });
    }

    /// Goes forward in `page`'s history, if it can.
    pub fn go_forward(&self, page: PageId) {
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            if let Some(go) = unsafe { (*browser).go_forward } {
                // SAFETY: as above.
                unsafe { go(browser) };
            }
        });
    }

    /// Loads `page` again.
    pub fn reload(&self, page: PageId) {
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            if let Some(reload) = unsafe { (*browser).reload } {
                // SAFETY: as above.
                unsafe { reload(browser) };
            }
        });
    }

    /// Loads `address` in `page`'s main frame, as if typed into its address bar (B4a). The
    /// caller decides which addresses a page may load.
    pub fn load(&self, page: PageId, address: &str) {
        let address = CefText::new(address);
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            let get_main_frame = unsafe { (*browser).get_main_frame };
            // SAFETY: as above; CEF gives the frame with a reference, given back below.
            let frame = get_main_frame.map_or(std::ptr::null_mut(), |get| unsafe { get(browser) });
            if frame.is_null() {
                return;
            }
            // SAFETY: a frame CEF gave, on the main thread.
            if let Some(load_url) = unsafe { (*frame).load_url } {
                // SAFETY: as above; CEF copies the address, which lives over the call.
                unsafe { load_url(frame, &address.as_cef()) };
            }
            // SAFETY: the frame's reference, used no more.
            unsafe { give_back(frame) };
        });
    }

    /// Stops `page`'s load, if it loads (B4a).
    pub fn stop(&self, page: PageId) {
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            if let Some(stop) = unsafe { (*browser).stop_load } {
                // SAFETY: as above.
                unsafe { stop(browser) };
            }
        });
    }
}
