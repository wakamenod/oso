//! A client of oso's (ADR 0206, "The crates"): the object CEF asks, for a browser, for each of
//! its handlers, which oso makes once and keeps with it. Pages get one (`handlers::make`), and
//! browsers oso did not make another (`foreign`, B5b).
//!
//! Must not depend on: the handlers themselves; a client only gives them.

use super::{base, data, leak};
use crate::capi::{
    _cef_client_t, _cef_dialog_handler_t, _cef_display_handler_t, _cef_download_handler_t,
    _cef_focus_handler_t, _cef_jsdialog_handler_t, _cef_keyboard_handler_t,
    _cef_life_span_handler_t, _cef_load_handler_t, _cef_permission_handler_t,
    _cef_request_handler_t, cef_client_t, cef_dialog_handler_t, cef_display_handler_t,
    cef_download_handler_t, cef_focus_handler_t, cef_jsdialog_handler_t, cef_keyboard_handler_t,
    cef_life_span_handler_t, cef_load_handler_t, cef_permission_handler_t, cef_request_handler_t,
};

/// The client's handlers, which it gives CEF when asked.
pub(super) struct ClientData {
    pub(super) life: *mut cef_life_span_handler_t,
    pub(super) request: *mut cef_request_handler_t,
    pub(super) jsdialog: *mut cef_jsdialog_handler_t,
    pub(super) dialog: *mut cef_dialog_handler_t,
    pub(super) display: *mut cef_display_handler_t,
    pub(super) load: *mut cef_load_handler_t,
    pub(super) focus: *mut cef_focus_handler_t,
    pub(super) keyboard: *mut cef_keyboard_handler_t,
    pub(super) permission: *mut cef_permission_handler_t,
    pub(super) download: *mut cef_download_handler_t,
}

/// Makes a client over `data`, its handlers, for good. A null handler is CEF's default.
pub(super) fn make(data: ClientData) -> *mut cef_client_t {
    leak(
        cef_client_t {
            base: base::<cef_client_t>(),
            get_life_span_handler: Some(get_life_span_handler),
            get_request_handler: Some(get_request_handler),
            get_jsdialog_handler: Some(get_jsdialog_handler),
            get_dialog_handler: Some(get_dialog_handler),
            get_display_handler: Some(get_display_handler),
            get_load_handler: Some(get_load_handler),
            get_focus_handler: Some(get_focus_handler),
            get_keyboard_handler: Some(get_keyboard_handler),
            get_permission_handler: Some(get_permission_handler),
            get_download_handler: Some(get_download_handler),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        data,
    )
}

unsafe extern "C" fn get_life_span_handler(
    this: *mut _cef_client_t,
) -> *mut _cef_life_span_handler_t {
    // SAFETY: CEF calls it on the client `make` made, with this data.
    unsafe { data::<_, ClientData>(this) }.life
}

unsafe extern "C" fn get_display_handler(this: *mut _cef_client_t) -> *mut _cef_display_handler_t {
    // SAFETY: as in `get_life_span_handler`.
    unsafe { data::<_, ClientData>(this) }.display
}

unsafe extern "C" fn get_load_handler(this: *mut _cef_client_t) -> *mut _cef_load_handler_t {
    // SAFETY: as in `get_life_span_handler`.
    unsafe { data::<_, ClientData>(this) }.load
}

unsafe extern "C" fn get_focus_handler(this: *mut _cef_client_t) -> *mut _cef_focus_handler_t {
    // SAFETY: as in `get_life_span_handler`.
    unsafe { data::<_, ClientData>(this) }.focus
}

unsafe extern "C" fn get_keyboard_handler(
    this: *mut _cef_client_t,
) -> *mut _cef_keyboard_handler_t {
    // SAFETY: as in `get_life_span_handler`.
    unsafe { data::<_, ClientData>(this) }.keyboard
}

unsafe extern "C" fn get_request_handler(this: *mut _cef_client_t) -> *mut _cef_request_handler_t {
    // SAFETY: as above.
    unsafe { data::<_, ClientData>(this) }.request
}

unsafe extern "C" fn get_jsdialog_handler(
    this: *mut _cef_client_t,
) -> *mut _cef_jsdialog_handler_t {
    // SAFETY: as above.
    unsafe { data::<_, ClientData>(this) }.jsdialog
}

unsafe extern "C" fn get_permission_handler(
    this: *mut _cef_client_t,
) -> *mut _cef_permission_handler_t {
    // SAFETY: as above.
    unsafe { data::<_, ClientData>(this) }.permission
}

unsafe extern "C" fn get_download_handler(
    this: *mut _cef_client_t,
) -> *mut _cef_download_handler_t {
    // SAFETY: as above.
    unsafe { data::<_, ClientData>(this) }.download
}

unsafe extern "C" fn get_dialog_handler(this: *mut _cef_client_t) -> *mut _cef_dialog_handler_t {
    // SAFETY: as above.
    unsafe { data::<_, ClientData>(this) }.dialog
}
