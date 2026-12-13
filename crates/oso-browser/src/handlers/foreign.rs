//! Browsers oso did not make (ADR 0206, B5b): a tab or a window an extension opens
//! (`chrome.tabs.create`, `chrome.windows.create`, `chrome.runtime.openOptionsPage`) is a
//! browser of Chrome's own style, in a window of its own that cannot be shown in oso's, which
//! CEF gives the client [`make`] makes (`GetDefaultClient`). Such a browser loads nothing: each
//! address its main frame would load is cancelled and told to oso (`Event::Opened`), which may
//! open it in a page buffer of its own; and the browser is closed as soon as it is made.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.
//!
//! - Its popups are refused, a new tab from it too, and every request it makes would go through
//!   the same handler as a page's (`navigation`), though none is made once its loads are
//!   cancelled.
//! - Its dialogs, file choosers and authentications are refused at once, with no question:
//!   oso asks the person only for its own pages. Its permissions are refused, as a page's.

use std::ffi::c_int;

use super::{ClientData, Event, Hooks, data, give_back, leak, navigation, permissions};
use crate::capi::{
    _cef_auth_callback_t, _cef_browser_t, _cef_dialog_handler_t, _cef_file_dialog_callback_t,
    _cef_frame_t, _cef_jsdialog_callback_t, _cef_jsdialog_handler_t, _cef_life_span_handler_t,
    _cef_request_handler_t, _cef_request_t, cef_browser_t, cef_client_t, cef_dialog_handler_t,
    cef_file_dialog_mode_t, cef_jsdialog_handler_t, cef_jsdialog_type_t, cef_life_span_handler_t,
    cef_request_handler_t, cef_string_list_t, cef_string_t,
};
use crate::strings::units;

/// The most UTF-16 units of an address told, as of a page's (`display`).
const MOST_ADDRESS: usize = 4096;

/// Makes the client for browsers oso did not make, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_client_t {
    let life = leak(
        cef_life_span_handler_t {
            base: super::base::<cef_life_span_handler_t>(),
            on_before_popup: Some(super::refuse_popup),
            on_after_created: Some(on_after_created),
            do_close: Some(do_close),
            on_before_close: Some(on_before_close),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        hooks,
    );
    let request = leak(
        cef_request_handler_t {
            base: super::base::<cef_request_handler_t>(),
            on_before_browse: Some(on_before_browse),
            on_open_urlfrom_tab: Some(on_open_urlfrom_tab),
            get_resource_request_handler: Some(navigation::get_resource_request_handler),
            get_auth_credentials: Some(get_auth_credentials),
            on_certificate_error: Some(navigation::on_certificate_error),
            on_select_client_certificate: Some(navigation::on_select_client_certificate),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        (hooks, navigation::make_resource(hooks)),
    );
    super::client::make(ClientData {
        life,
        request,
        jsdialog: leak(
            cef_jsdialog_handler_t {
                base: super::base::<cef_jsdialog_handler_t>(),
                on_jsdialog: Some(on_jsdialog),
                on_before_unload_dialog: Some(on_before_unload_dialog),
                // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
                ..unsafe { std::mem::zeroed() }
            },
            (),
        ),
        dialog: leak(
            cef_dialog_handler_t {
                base: super::base::<cef_dialog_handler_t>(),
                on_file_dialog: Some(on_file_dialog),
            },
            (),
        ),
        display: std::ptr::null_mut(),
        load: std::ptr::null_mut(),
        focus: std::ptr::null_mut(),
        // An extension's own page leaves its keys to CEF: no field of it is left for oso.
        keyboard: std::ptr::null_mut(),
        permission: permissions::make(hooks),
        download: std::ptr::null_mut(),
    })
}

/// The browser is closed as soon as it is made, its window hidden first with no animation: oso
/// shows none of Chrome's windows. Chrome shows the window before this, so it may be on screen
/// for a moment.
unsafe extern "C" fn on_after_created(
    _: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    if let Some(get_host) = unsafe { browser.as_ref() }.and_then(|browser| browser.get_host) {
        // SAFETY: as above; the host comes with a reference, given back below.
        let host = unsafe { get_host(browser) };
        // SAFETY: a valid host or null.
        let window = unsafe { host.as_ref() }.and_then(|host| host.get_window_handle);
        // SAFETY: as above; the handle is the browser's view, which CEF keeps.
        let view = window.map_or(std::ptr::null_mut(), |get| unsafe { get(host) });
        if let Some(view) = std::ptr::NonNull::new(view) {
            // SAFETY: CEF's live view of the browser, on the main thread, where CEF calls this.
            unsafe { oso_platform::window::hide_foreign_window(view) };
        }
        // SAFETY: a valid host or null.
        if let Some(close) = unsafe { host.as_ref() }.and_then(|host| host.close_browser) {
            // SAFETY: a valid host, on the main thread; 1 closes without asking the page.
            unsafe { close(host, 1) };
        }
        // SAFETY: the host's reference, used no more.
        unsafe { give_back(host) };
    }
    // SAFETY: the browser's reference, used no more.
    unsafe { give_back(browser) };
}

/// False: CEF closes the browser's window itself, as it is not oso's.
unsafe extern "C" fn do_close(
    _: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) -> c_int {
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    0
}

unsafe extern "C" fn on_before_close(
    _: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
}

/// True cancels: the browser loads nothing. What its main frame would load is told.
unsafe extern "C" fn on_before_browse(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    _: c_int,
    _: c_int,
) -> c_int {
    // SAFETY: CEF calls it on the request handler `make` made, with its data.
    let hooks: &Hooks = unsafe { data::<_, navigation::RequestData>(this) }.0;
    // SAFETY: CEF hands a valid frame or null.
    let is_main = unsafe { frame.as_ref() }.and_then(|methods| methods.is_main);
    // SAFETY: a valid frame's own function, which takes the frame itself.
    let main = is_main.is_some_and(|is_main| unsafe { is_main(frame) } != 0);
    if main {
        // SAFETY: a valid request of CEF's or null, for the call.
        let address = unsafe { address_of(hooks, request) };
        if !address.is_empty() {
            (hooks.events)(Event::Opened { address });
        }
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    1
}

/// True cancels: no new tab either.
unsafe extern "C" fn on_open_urlfrom_tab(
    _: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    _: *const cef_string_t,
    _: crate::capi::cef_window_open_disposition_t,
    _: c_int,
) -> c_int {
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    1
}

/// False cancels the request: no authentication is asked.
unsafe extern "C" fn get_auth_credentials(
    _: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: c_int,
    _: *const cef_string_t,
    _: c_int,
    _: *const cef_string_t,
    _: *const cef_string_t,
    callback: *mut _cef_auth_callback_t,
) -> c_int {
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    0
}

/// A dialog is suppressed, as if answered no.
unsafe extern "C" fn on_jsdialog(
    _: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: cef_jsdialog_type_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
    callback: *mut _cef_jsdialog_callback_t,
    suppress: *mut c_int,
) -> c_int {
    // SAFETY: CEF gives a place for the answer, valid for the call, or null.
    if let Some(suppress) = unsafe { suppress.as_mut() } {
        *suppress = 1;
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    0
}

/// Leaving is let be, with no question.
unsafe extern "C" fn on_before_unload_dialog(
    _: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: c_int,
    callback: *mut _cef_jsdialog_callback_t,
) -> c_int {
    // SAFETY: a valid callback or null, for the call.
    if let Some(cont) = unsafe { callback.as_ref() }.and_then(|callback| callback.cont) {
        // SAFETY: as above; 1 lets it be left, with no text.
        unsafe { cont(callback, 1, std::ptr::null()) };
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    1
}

/// A file chooser is cancelled.
unsafe extern "C" fn on_file_dialog(
    _: *mut _cef_dialog_handler_t,
    browser: *mut _cef_browser_t,
    _: cef_file_dialog_mode_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
    _: cef_string_list_t,
    _: cef_string_list_t,
    _: cef_string_list_t,
    callback: *mut _cef_file_dialog_callback_t,
) -> c_int {
    // SAFETY: a valid callback or null, for the call.
    if let Some(cancel) = unsafe { callback.as_ref() }.and_then(|callback| callback.cancel) {
        // SAFETY: as above.
        unsafe { cancel(callback) };
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    1
}

/// `request`'s address, cut to [`MOST_ADDRESS`] UTF-16 units, the string CEF gave freed.
///
/// # Safety
///
/// `request` is a valid request of CEF's or null, for the call.
unsafe fn address_of(hooks: &Hooks, request: *mut _cef_request_t) -> String {
    // SAFETY: the caller's promise.
    let Some(get_url) = unsafe { request.as_ref() }.and_then(|request| request.get_url) else {
        return String::new();
    };
    // SAFETY: as above; the string is CEF's to be freed by its taker.
    let url = unsafe { get_url(request) };
    if url.is_null() {
        return String::new();
    }
    // SAFETY: a valid string of CEF's, read before it is freed.
    let whole = unsafe { units(url) };
    let address = String::from_utf16_lossy(&whole[..whole.len().min(MOST_ADDRESS)]);
    // SAFETY: CEF gave it to be freed by its taker, once.
    unsafe { (hooks.table.string_userfree_free)(url) };
    address
}
