//! Whether a page is loading (ADR 0206, B2c), told to oso for its buffer's modeline, with how far
//! it has got, which the display handler tells.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{_cef_browser_t, _cef_load_handler_t, cef_load_handler_t};

/// Makes the load handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_load_handler_t {
    leak(
        cef_load_handler_t {
            base: super::base::<cef_load_handler_t>(),
            on_loading_state_change: Some(on_loading_state_change),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        hooks,
    )
}

unsafe extern "C" fn on_loading_state_change(
    this: *mut _cef_load_handler_t,
    browser: *mut _cef_browser_t,
    loading: c_int,
    _: c_int,
    _: c_int,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        (hooks.events)(Event::Loading {
            page,
            loading: loading != 0,
        });
    }
}
