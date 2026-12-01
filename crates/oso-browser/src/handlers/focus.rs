//! Whether a page may take the keyboard (ADR 0206, B3a): only the page oso lets have it, which
//! is the one its selected window shows while nothing of oso's is open. A page's own wish, a
//! script's `focus()` or a load, is refused otherwise, so that a page never takes the keys
//! typed into oso's prompt.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::{Hooks, data, give_back, id_of, leak};
use crate::capi::{_cef_browser_t, _cef_focus_handler_t, cef_focus_handler_t, cef_focus_source_t};

/// Makes the focus handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_focus_handler_t {
    leak(
        cef_focus_handler_t {
            base: super::base::<cef_focus_handler_t>(),
            on_take_focus: None,
            on_set_focus: Some(on_set_focus),
            on_got_focus: None,
        },
        hooks,
    )
}

/// True cancels: every page but the one oso lets have the keyboard.
unsafe extern "C" fn on_set_focus(
    this: *mut _cef_focus_handler_t,
    browser: *mut _cef_browser_t,
    _: cef_focus_source_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let allowed = page.is_some() && page == hooks.pages().focus;
    c_int::from(!allowed)
}
