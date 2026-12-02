//! What a page shows of itself (ADR 0206, B2): its main frame's address and its title, told to
//! oso, which names the page's buffer by the address's host and writes both in it. Both are a
//! site's text: they are cut to a bound here, and oso shows them as untrusted text.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_display_handler_t, _cef_frame_t, cef_display_handler_t, cef_string_t,
};
use crate::strings;

/// The most UTF-16 units of an address told: a `data:` address can hold a whole page.
pub(super) const ADDRESS_UNITS: usize = 4096;
/// The most UTF-16 units of a title told.
const TITLE_UNITS: usize = 512;

/// Makes the display handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_display_handler_t {
    leak(
        cef_display_handler_t {
            base: super::base::<cef_display_handler_t>(),
            on_address_change: Some(on_address_change),
            on_title_change: Some(on_title_change),
            on_loading_progress_change: Some(on_loading_progress_change),
            on_favicon_urlchange: Some(super::favicons::on_favicon_urlchange),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        hooks,
    )
}

unsafe extern "C" fn on_address_change(
    this: *mut _cef_display_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    url: *const cef_string_t,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF hands a valid frame or null.
    let is_main = unsafe { frame.as_ref() }.and_then(|methods| methods.is_main);
    // SAFETY: a valid frame's own function, which takes the frame itself.
    let main = is_main.is_some_and(|is_main| unsafe { is_main(frame) } != 0);
    // SAFETY: `url` is CEF's string or null, for the call.
    let address = (!url.is_null()).then(|| unsafe { cut(url, ADDRESS_UNITS) });
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let (Some(page), true, Some(address)) = (page, main, address) {
        super::popups::page_moved(hooks, page);
        (hooks.events)(Event::Address { page, address });
    }
}

unsafe extern "C" fn on_title_change(
    this: *mut _cef_display_handler_t,
    browser: *mut _cef_browser_t,
    title: *const cef_string_t,
) {
    // SAFETY: as in `on_address_change`.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: as in `on_address_change`.
    let page = unsafe { id_of(browser) };
    // SAFETY: as for `url` there.
    let title = (!title.is_null()).then(|| unsafe { cut(title, TITLE_UNITS) });
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    if let (Some(page), Some(title)) = (page, title) {
        (hooks.events)(Event::Title { page, title });
    }
}

unsafe extern "C" fn on_loading_progress_change(
    this: *mut _cef_display_handler_t,
    browser: *mut _cef_browser_t,
    progress: f64,
) {
    // SAFETY: as in `on_address_change`.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: as in `on_address_change`.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        (hooks.events)(Event::Progress {
            page,
            percent: percent(progress),
        });
    }
}

/// `progress`, from 0 to 1, as a whole percentage; anything else CEF gives is held to that.
fn percent(progress: f64) -> u8 {
    let percent = (progress.clamp(0.0, 1.0) * 100.0).round();
    // From 0 to 100, so it fits; NaN, which `clamp` keeps, becomes 0.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "from 0 to 100"
    )]
    let percent = percent as u8;
    percent
}

/// CEF's string as Rust's, at most `most` UTF-16 units of it, any unpaired surrogate
/// replaced.
///
/// # Safety
///
/// `string` is a valid string of CEF's, for the call.
pub(super) unsafe fn cut(string: *const cef_string_t, most: usize) -> String {
    // SAFETY: the caller's promise.
    let units = unsafe { strings::units(string) };
    String::from_utf16_lossy(&units[..units.len().min(most)])
}

#[cfg(test)]
mod tests {
    use super::{ADDRESS_UNITS, cut, percent};

    #[test]
    fn progress_is_a_whole_percentage() {
        assert_eq!(percent(0.404), 40);
        assert_eq!(percent(1.0), 100);
        assert_eq!(percent(7.0), 100);
        assert_eq!(percent(-1.0), 0);
        assert_eq!(percent(f64::NAN), 0);
    }
    use crate::strings::CefText;

    #[test]
    fn a_site_s_long_text_is_cut() {
        let long = CefText::new(&"a".repeat(ADDRESS_UNITS + 10));
        // SAFETY: `long` lives over the call.
        let cut_long = unsafe { cut(&long.as_cef(), ADDRESS_UNITS) };
        assert_eq!(cut_long.len(), ADDRESS_UNITS);
        let short = CefText::new("Example");
        // SAFETY: as above.
        let cut_short = unsafe { cut(&short.as_cef(), 512) };
        assert_eq!(cut_short, "Example");
    }
}
