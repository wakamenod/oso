//! What a page asks with a dialog, until oso's own prompts for them (ADR 0206, "Browsing", B4):
//! JavaScript's `alert`, `confirm` and `prompt` are suppressed, a page's question before it is
//! left is answered "leave", and a file chooser is cancelled. CEF's own dialogs would be native
//! windows over oso's, with a page's text, run in a nested run loop that holds oso's events.
//!
//! Must not depend on: `runtime`; these are among the objects it starts CEF with.

use std::ffi::c_int;

use super::{give_back, leak};
use crate::capi::{
    _cef_browser_t, _cef_dialog_handler_t, _cef_file_dialog_callback_t, _cef_jsdialog_callback_t,
    _cef_jsdialog_handler_t, cef_dialog_handler_t, cef_file_dialog_mode_t, cef_jsdialog_handler_t,
    cef_jsdialog_type_t, cef_string_list_t, cef_string_t,
};

/// Makes the JavaScript dialog handler, for good.
pub(super) fn make_jsdialog() -> *mut cef_jsdialog_handler_t {
    leak(
        cef_jsdialog_handler_t {
            base: super::base::<cef_jsdialog_handler_t>(),
            on_jsdialog: Some(on_jsdialog),
            on_before_unload_dialog: Some(on_before_unload_dialog),
            on_reset_dialog_state: None,
            on_dialog_closed: None,
        },
        (),
    )
}

/// Makes the file dialog handler, for good.
pub(super) fn make_dialog() -> *mut cef_dialog_handler_t {
    leak(
        cef_dialog_handler_t {
            base: super::base::<cef_dialog_handler_t>(),
            on_file_dialog: Some(on_file_dialog),
        },
        (),
    )
}

unsafe extern "C" fn on_jsdialog(
    _: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: cef_jsdialog_type_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
    callback: *mut _cef_jsdialog_callback_t,
    suppress_message: *mut c_int,
) -> c_int {
    // SAFETY: CEF gives a place for the answer, valid for the call, or null.
    if let Some(suppress) = unsafe { suppress_message.as_mut() } {
        // Suppressed, as CEF prefers to running the callback at once: the page goes on as if
        // the person had dismissed it.
        *suppress = 1;
    }
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(callback) };
    // False with the message suppressed: no dialog.
    0
}

unsafe extern "C" fn on_before_unload_dialog(
    _: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: c_int,
    callback: *mut _cef_jsdialog_callback_t,
) -> c_int {
    // SAFETY: a valid callback or null, for the call.
    if let Some(cont) = unsafe { callback.as_ref() }.and_then(|callback| callback.cont) {
        // SAFETY: as above; 1 lets the page be left, with no text.
        unsafe { cont(callback, 1, std::ptr::null()) };
    }
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(callback) };
    // True: answered, so no dialog.
    1
}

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
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(callback) };
    // True: answered, so no chooser.
    1
}
