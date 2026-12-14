//! Whether a page is loading (ADR 0206, B2c), told to oso for its buffer's modeline, with how far
//! it has got, which the display handler tells, and a main frame's load that failed (ADR 0313).
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::display::{ADDRESS_UNITS, cut};
use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_frame_t, _cef_load_handler_t, cef_errorcode_t, cef_load_handler_t,
    cef_string_t,
};

/// Makes the load handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_load_handler_t {
    leak(
        cef_load_handler_t {
            base: super::base::<cef_load_handler_t>(),
            on_loading_state_change: Some(on_loading_state_change),
            on_load_error: Some(on_load_error),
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

/// Tells oso that a page's main frame could not load, unless the load was stopped
/// (`ERR_ABORTED`: the person's stop, a download, or a refusal of oso's) or its certificate was
/// refused, which the request handler tells.
unsafe extern "C" fn on_load_error(
    this: *mut _cef_load_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    code: cef_errorcode_t,
    _: *const cef_string_t,
    failed: *const cef_string_t,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF hands a valid frame or null.
    let is_main = unsafe { frame.as_ref() }.and_then(|methods| methods.is_main);
    // SAFETY: a valid frame's own function, which takes the frame itself.
    let main = is_main.is_some_and(|is_main| unsafe { is_main(frame) } != 0);
    // SAFETY: `failed` is CEF's string or null, for the call.
    let address = (!failed.is_null()).then(|| unsafe { cut(failed, ADDRESS_UNITS) });
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    let Some((why, name)) = failure(code) else {
        return;
    };
    if let (Some(page), true, Some(address)) = (page, main, address) {
        (hooks.events)(Event::LoadFailed {
            page,
            address,
            why,
            name,
            code,
        });
    }
}

/// Why a load failed, in words, and Chromium's name for it; none for a load that was stopped,
/// or a certificate's error.
fn failure(code: cef_errorcode_t) -> Option<(&'static str, &'static str)> {
    use crate::capi::{
        ERR_ABORTED, ERR_ACCESS_DENIED, ERR_ADDRESS_UNREACHABLE, ERR_BLOCKED_BY_ADMINISTRATOR,
        ERR_BLOCKED_BY_CLIENT, ERR_BLOCKED_BY_RESPONSE, ERR_CONNECTION_CLOSED,
        ERR_CONNECTION_FAILED, ERR_CONNECTION_REFUSED, ERR_CONNECTION_RESET,
        ERR_CONNECTION_TIMED_OUT, ERR_EMPTY_RESPONSE, ERR_FILE_NOT_FOUND,
        ERR_INTERNET_DISCONNECTED, ERR_INVALID_RESPONSE, ERR_INVALID_URL, ERR_NAME_NOT_RESOLVED,
        ERR_NAME_RESOLUTION_FAILED, ERR_NETWORK_CHANGED, ERR_PROXY_CONNECTION_FAILED,
        ERR_SSL_PROTOCOL_ERROR, ERR_SSL_VERSION_OR_CIPHER_MISMATCH, ERR_TIMED_OUT,
        ERR_TOO_MANY_REDIRECTS,
    };
    // Chromium's certificate errors are -200 to -299 (B4d says them).
    if code == ERR_ABORTED || (-299..=-200).contains(&code) {
        return None;
    }
    Some(match code {
        ERR_CONNECTION_REFUSED => ("connection refused", "ERR_CONNECTION_REFUSED"),
        ERR_CONNECTION_RESET => ("connection reset", "ERR_CONNECTION_RESET"),
        ERR_CONNECTION_CLOSED => ("connection closed", "ERR_CONNECTION_CLOSED"),
        ERR_CONNECTION_FAILED => ("connection failed", "ERR_CONNECTION_FAILED"),
        ERR_CONNECTION_TIMED_OUT => ("connection timed out", "ERR_CONNECTION_TIMED_OUT"),
        ERR_TIMED_OUT => ("timed out", "ERR_TIMED_OUT"),
        ERR_NAME_NOT_RESOLVED => ("no such host", "ERR_NAME_NOT_RESOLVED"),
        ERR_NAME_RESOLUTION_FAILED => (
            "the host's name was not found",
            "ERR_NAME_RESOLUTION_FAILED",
        ),
        ERR_INTERNET_DISCONNECTED => ("no network", "ERR_INTERNET_DISCONNECTED"),
        ERR_NETWORK_CHANGED => ("the network changed", "ERR_NETWORK_CHANGED"),
        ERR_ADDRESS_UNREACHABLE => ("address unreachable", "ERR_ADDRESS_UNREACHABLE"),
        ERR_PROXY_CONNECTION_FAILED => ("the proxy refused", "ERR_PROXY_CONNECTION_FAILED"),
        ERR_SSL_PROTOCOL_ERROR => ("a TLS error", "ERR_SSL_PROTOCOL_ERROR"),
        ERR_SSL_VERSION_OR_CIPHER_MISMATCH => (
            "no TLS both sides speak",
            "ERR_SSL_VERSION_OR_CIPHER_MISMATCH",
        ),
        ERR_EMPTY_RESPONSE => ("an empty response", "ERR_EMPTY_RESPONSE"),
        ERR_INVALID_RESPONSE => ("an invalid response", "ERR_INVALID_RESPONSE"),
        ERR_TOO_MANY_REDIRECTS => ("too many redirects", "ERR_TOO_MANY_REDIRECTS"),
        ERR_INVALID_URL => ("an invalid address", "ERR_INVALID_URL"),
        ERR_FILE_NOT_FOUND => ("no such file", "ERR_FILE_NOT_FOUND"),
        ERR_ACCESS_DENIED => ("access denied", "ERR_ACCESS_DENIED"),
        ERR_BLOCKED_BY_CLIENT => ("blocked by an extension", "ERR_BLOCKED_BY_CLIENT"),
        ERR_BLOCKED_BY_ADMINISTRATOR => ("blocked by policy", "ERR_BLOCKED_BY_ADMINISTRATOR"),
        ERR_BLOCKED_BY_RESPONSE => ("blocked by the site", "ERR_BLOCKED_BY_RESPONSE"),
        _ => ("an error CEF did not name", ""),
    })
}

#[cfg(test)]
mod tests {
    use super::failure;
    use crate::capi::{ERR_ABORTED, ERR_CERT_COMMON_NAME_INVALID, ERR_CONNECTION_REFUSED};

    #[test]
    fn a_stopped_load_and_a_certificate_s_error_are_not_failures_and_the_rest_are_named() {
        assert_eq!(failure(ERR_ABORTED), None);
        assert_eq!(failure(ERR_CERT_COMMON_NAME_INVALID), None);
        assert_eq!(
            failure(ERR_CONNECTION_REFUSED),
            Some(("connection refused", "ERR_CONNECTION_REFUSED"))
        );
        assert_eq!(failure(-999), Some(("an error CEF did not name", "")));
    }
}
