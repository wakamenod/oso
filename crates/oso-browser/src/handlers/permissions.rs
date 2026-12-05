//! What a page asks permission for (ADR 0206, "Browsing", B4d): the camera, the microphone,
//! the screen, a place, notifications, MIDI, USB, reading the clipboard and every other
//! permission Chromium asks about, the local network's among them, all refused without asking,
//! so that oso needs no entitlement or usage text for them; Bluetooth asks no permission here,
//! and has its own text (ADR 0206, "Bluetooth"), as the local network has for the pages the
//! person opens there (ADR 0206, "Devices and the local network"). oso is told what was
//! refused, by the first kind asked.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::{Event, Hooks, Refusal, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_frame_t, _cef_media_access_callback_t, _cef_permission_handler_t,
    _cef_permission_prompt_callback_t, CEF_MEDIA_PERMISSION_DESKTOP_AUDIO_CAPTURE,
    CEF_MEDIA_PERMISSION_DESKTOP_VIDEO_CAPTURE, CEF_MEDIA_PERMISSION_DEVICE_AUDIO_CAPTURE,
    CEF_MEDIA_PERMISSION_DEVICE_VIDEO_CAPTURE, CEF_PERMISSION_RESULT_DENY,
    CEF_PERMISSION_TYPE_CAMERA_PAN_TILT_ZOOM, CEF_PERMISSION_TYPE_CAMERA_STREAM,
    CEF_PERMISSION_TYPE_CLIPBOARD, CEF_PERMISSION_TYPE_GEOLOCATION, CEF_PERMISSION_TYPE_MIC_STREAM,
    CEF_PERMISSION_TYPE_MIDI_SYSEX, CEF_PERMISSION_TYPE_NOTIFICATIONS, cef_permission_handler_t,
    cef_string_t,
};

/// Makes the permission handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_permission_handler_t {
    leak(
        cef_permission_handler_t {
            base: super::base::<cef_permission_handler_t>(),
            on_request_media_access_permission: Some(on_request_media_access_permission),
            on_show_permission_prompt: Some(on_show_permission_prompt),
            on_dismiss_permission_prompt: None,
        },
        hooks,
    )
}

/// What a media request asks for, in words, by the first kind it holds.
pub(crate) fn media_kind(requested: u32) -> &'static str {
    if requested & CEF_MEDIA_PERMISSION_DEVICE_VIDEO_CAPTURE != 0 {
        "the camera"
    } else if requested & CEF_MEDIA_PERMISSION_DEVICE_AUDIO_CAPTURE != 0 {
        "the microphone"
    } else if requested
        & (CEF_MEDIA_PERMISSION_DESKTOP_VIDEO_CAPTURE | CEF_MEDIA_PERMISSION_DESKTOP_AUDIO_CAPTURE)
        != 0
    {
        "the screen"
    } else {
        "a device"
    }
}

/// What a permission prompt asks for, in words, by the first kind it holds.
pub(crate) fn prompt_kind(requested: u32) -> &'static str {
    let kinds: [(u32, &'static str); 7] = [
        (
            CEF_PERMISSION_TYPE_CAMERA_STREAM | CEF_PERMISSION_TYPE_CAMERA_PAN_TILT_ZOOM,
            "the camera",
        ),
        (CEF_PERMISSION_TYPE_MIC_STREAM, "the microphone"),
        (CEF_PERMISSION_TYPE_GEOLOCATION, "your location"),
        (CEF_PERMISSION_TYPE_NOTIFICATIONS, "notifications"),
        (CEF_PERMISSION_TYPE_CLIPBOARD, "the clipboard"),
        (CEF_PERMISSION_TYPE_MIDI_SYSEX, "MIDI devices"),
        (u32::MAX, "a permission"),
    ];
    (kinds.iter())
        .find(|(bits, _)| requested & bits != 0)
        .map_or("a permission", |(_, kind)| kind)
}

/// Refuses: the callback is cancelled, which denies every device asked for.
unsafe extern "C" fn on_request_media_access_permission(
    this: *mut _cef_permission_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    _: *const cef_string_t,
    requested: u32,
    callback: *mut _cef_media_access_callback_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid callback or null, for the call.
    if let Some(cancel) = unsafe { callback.as_ref() }.and_then(|callback| callback.cancel) {
        // SAFETY: as above.
        unsafe { cancel(callback) };
    }
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        let refusal = Refusal::Permission(media_kind(requested));
        (hooks.events)(Event::Refused { page, refusal });
    }
    // True: answered.
    1
}

/// Refuses, as if the person had said no, with no prompt shown.
unsafe extern "C" fn on_show_permission_prompt(
    this: *mut _cef_permission_handler_t,
    browser: *mut _cef_browser_t,
    _: u64,
    _: *const cef_string_t,
    requested: u32,
    callback: *mut _cef_permission_prompt_callback_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid callback or null, for the call.
    if let Some(cont) = unsafe { callback.as_ref() }.and_then(|callback| callback.cont) {
        // SAFETY: as above.
        unsafe { cont(callback, CEF_PERMISSION_RESULT_DENY) };
    }
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        let refusal = Refusal::Permission(prompt_kind(requested));
        (hooks.events)(Event::Refused { page, refusal });
    }
    // True: answered.
    1
}

#[cfg(test)]
mod tests {
    use super::{media_kind, prompt_kind};
    use crate::capi::{
        CEF_MEDIA_PERMISSION_DESKTOP_VIDEO_CAPTURE, CEF_MEDIA_PERMISSION_DEVICE_AUDIO_CAPTURE,
        CEF_PERMISSION_TYPE_CLIPBOARD, CEF_PERMISSION_TYPE_GEOLOCATION,
        CEF_PERMISSION_TYPE_SENSORS,
    };

    #[test]
    fn a_refusal_names_what_was_asked() {
        assert_eq!(
            media_kind(CEF_MEDIA_PERMISSION_DEVICE_AUDIO_CAPTURE),
            "the microphone"
        );
        assert_eq!(
            media_kind(CEF_MEDIA_PERMISSION_DESKTOP_VIDEO_CAPTURE),
            "the screen"
        );
        assert_eq!(
            prompt_kind(CEF_PERMISSION_TYPE_GEOLOCATION),
            "your location"
        );
        assert_eq!(prompt_kind(CEF_PERMISSION_TYPE_CLIPBOARD), "the clipboard");
        assert_eq!(prompt_kind(CEF_PERMISSION_TYPE_SENSORS), "a permission");
    }
}
