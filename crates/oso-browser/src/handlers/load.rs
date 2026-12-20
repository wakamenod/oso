//! Whether a page is loading (ADR 0206, B2c), told to oso for its buffer's modeline, with how far
//! it has got, which the display handler tells, and a main frame's load that failed (ADR 0313).
//! A main frame's new document takes the page's file chooser away (B4e).
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::display::{ADDRESS_UNITS, cut};
use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_frame_t, _cef_load_handler_t, cef_errorcode_t, cef_load_handler_t,
    cef_string_t, cef_transition_type_t,
};

/// Makes the load handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_load_handler_t {
    leak(
        cef_load_handler_t {
            base: super::base::<cef_load_handler_t>(),
            on_loading_state_change: Some(on_loading_state_change),
            on_load_start: Some(on_load_start),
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

/// A frame shows another document, not for a move within one, as by `history.pushState`: the main
/// frame's takes the page's file chooser away.
unsafe extern "C" fn on_load_start(
    this: *mut _cef_load_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    _: cef_transition_type_t,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF hands a valid frame or null.
    let is_main = unsafe { frame.as_ref() }.and_then(|methods| methods.is_main);
    // SAFETY: a valid frame's own function, which takes the frame itself.
    let main = is_main.is_some_and(|is_main| unsafe { is_main(frame) } != 0);
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let (Some(page), true) = (page, main) {
        super::dialogs::reset_chooser(hooks, page);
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
    use std::cell::Cell;
    use std::ffi::c_int;
    use std::ptr::NonNull;
    use std::sync::{Arc, Mutex};

    use super::super::PageId;
    use super::super::dialogs::{Callback, Held};
    use super::super::reference_tests::{fake_browser, hooks};
    use super::{failure, make};
    use crate::capi::{
        _cef_file_dialog_callback_t, _cef_frame_t, ERR_ABORTED, ERR_CERT_COMMON_NAME_INVALID,
        ERR_CONNECTION_REFUSED, cef_base_ref_counted_t,
    };

    /// CEF's structure first, then how often its reference was given back.
    #[repr(C)]
    struct Fake<T> {
        cef: T,
        released: Cell<usize>,
    }

    unsafe extern "C" fn release<T>(base: *mut cef_base_ref_counted_t) -> c_int {
        // SAFETY: only the fakes below, whose first field is the base, are counted here.
        let fake = unsafe { &*base.cast::<Fake<T>>() };
        fake.released.set(fake.released.get() + 1);
        0
    }

    fn chooser() -> Box<Fake<_cef_file_dialog_callback_t>> {
        // SAFETY: all zeros is valid for CEF's structure.
        let mut cef: _cef_file_dialog_callback_t = unsafe { std::mem::zeroed() };
        cef.base.size = size_of::<_cef_file_dialog_callback_t>();
        cef.base.release = Some(release::<_cef_file_dialog_callback_t>);
        let released = Cell::new(0);
        Box::new(Fake { cef, released })
    }

    unsafe extern "C" fn yes(_: *mut _cef_frame_t) -> c_int {
        1
    }

    unsafe extern "C" fn no(_: *mut _cef_frame_t) -> c_int {
        0
    }

    fn frame(main: bool) -> Box<Fake<_cef_frame_t>> {
        // SAFETY: all zeros is valid for CEF's structure.
        let mut cef: _cef_frame_t = unsafe { std::mem::zeroed() };
        cef.base.size = size_of::<_cef_frame_t>();
        cef.base.release = Some(release::<_cef_frame_t>);
        cef.is_main = Some(if main { yes } else { no });
        let released = Cell::new(0);
        Box::new(Fake { cef, released })
    }

    #[test]
    fn a_main_frame_s_new_document_takes_its_page_s_chooser_away_and_an_embedded_one_s_does_not() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let hooks = hooks(Arc::clone(&told));
        let handler = make(hooks);
        // SAFETY: the handler `make` made, for good.
        let start = unsafe { (*handler).on_load_start }.unwrap();
        // The fake browser's page is 7.
        let (page, theirs, others) = (fake_browser(), chooser(), chooser());
        for (id, page, callback) in [(1, 7, &theirs), (2, 8, &others)] {
            hooks.pages().questions.push(Held {
                page: PageId(page),
                id,
                callback: Callback::Files(NonNull::from(&callback.cef)),
            });
        }
        let load = |frame: &Fake<_cef_frame_t>| {
            let browser = NonNull::from(&page.cef).as_ptr();
            let frame = NonNull::from(&frame.cef).as_ptr();
            // SAFETY: the handler `make` made, and a browser and a frame with a reference each.
            unsafe { start(handler, browser, frame, 0) };
        };
        let (embedded, main) = (frame(false), frame(true));
        load(&embedded);
        assert_eq!(theirs.released.get(), 0);
        assert_eq!(hooks.pages().questions.len(), 2);
        assert!(told.lock().unwrap().is_empty());

        load(&main);
        assert_eq!((theirs.released.get(), others.released.get()), (1, 0));
        let held: Vec<u32> = (hooks.pages().questions.iter())
            .map(|held| held.id)
            .collect();
        assert_eq!(held, [2], "another page's stands");
        assert_eq!(told.lock().unwrap().join("\n"), "ChooserReset(PageId(7))");

        // With none held, oso is told nothing; every reference goes back.
        load(&main);
        assert_eq!(told.lock().unwrap().len(), 1);
        assert_eq!((page.released.get(), main.released.get()), (3, 2));
        assert_eq!(embedded.released.get(), 1);
    }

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
