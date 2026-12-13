//! The keys a page left unhandled (ADR 0313, "Where the keys go"): `ESC` pressed in a field the
//! page did not take it for, as its own `keydown` handler would by calling `preventDefault`,
//! which oso then takes as leaving the field. CEF tells it once the renderer and the page's
//! scripts have had the key (`OnKeyEvent`); oso's own keys never come here, as the window
//! layer takes them before the page (B3a).
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_keyboard_handler_t, CEF_EVENTFLAG_ALT_DOWN, CEF_EVENTFLAG_COMMAND_DOWN,
    CEF_EVENTFLAG_CONTROL_DOWN, CEF_EVENTFLAG_SHIFT_DOWN, KEYEVENT_RAWKEYDOWN, cef_event_handle_t,
    cef_key_event_t, cef_keyboard_handler_t,
};

/// The key code of `ESC` in CEF's key events: Windows' `VK_ESCAPE`, on every platform.
const ESCAPE: c_int = 0x1B;

/// Makes the keyboard handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_keyboard_handler_t {
    leak(
        cef_keyboard_handler_t {
            base: super::base::<cef_keyboard_handler_t>(),
            on_pre_key_event: None,
            on_key_event: Some(on_key_event),
        },
        hooks,
    )
}

/// Whether `event` is `ESC` pressed with no modifier but the locks, in a field one types in.
fn escape_in_a_field(event: &cef_key_event_t) -> bool {
    let held = CEF_EVENTFLAG_SHIFT_DOWN
        | CEF_EVENTFLAG_CONTROL_DOWN
        | CEF_EVENTFLAG_ALT_DOWN
        | CEF_EVENTFLAG_COMMAND_DOWN;
    event.type_ == KEYEVENT_RAWKEYDOWN
        && event.windows_key_code == ESCAPE
        && event.modifiers & held == 0
        && event.focus_on_editable_field != 0
}

/// Tells oso of `ESC` a page left unhandled in a field, and says it was handled, so that it
/// goes nowhere else; any other key is left to CEF as before.
unsafe extern "C" fn on_key_event(
    this: *mut _cef_keyboard_handler_t,
    browser: *mut _cef_browser_t,
    event: *const cef_key_event_t,
    _: cef_event_handle_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid event or null, for the call; it is only read.
    let escape = unsafe { event.as_ref() }.is_some_and(escape_in_a_field);
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    match page {
        Some(page) if escape => {
            (hooks.events)(Event::Escaped(page));
            1
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{ESCAPE, escape_in_a_field};
    use crate::capi::{
        CEF_EVENTFLAG_CAPS_LOCK_ON, CEF_EVENTFLAG_SHIFT_DOWN, KEYEVENT_CHAR, KEYEVENT_RAWKEYDOWN,
        cef_key_event_t,
    };

    fn key(code: i32, modifiers: u32, field: bool) -> cef_key_event_t {
        cef_key_event_t {
            size: size_of::<cef_key_event_t>(),
            type_: KEYEVENT_RAWKEYDOWN,
            modifiers,
            windows_key_code: code,
            native_key_code: 53,
            is_system_key: 0,
            character: 27,
            unmodified_character: 27,
            focus_on_editable_field: i32::from(field),
        }
    }

    #[test]
    fn only_a_plain_escape_in_a_field_leaves_it() {
        assert!(escape_in_a_field(&key(ESCAPE, 0, true)));
        assert!(escape_in_a_field(&key(
            ESCAPE,
            CEF_EVENTFLAG_CAPS_LOCK_ON,
            true
        )));
        assert!(!escape_in_a_field(&key(ESCAPE, 0, false)));
        assert!(!escape_in_a_field(&key(
            ESCAPE,
            CEF_EVENTFLAG_SHIFT_DOWN,
            true
        )));
        assert!(!escape_in_a_field(&key(0x41, 0, true)));
        let typed = cef_key_event_t {
            type_: KEYEVENT_CHAR,
            ..key(ESCAPE, 0, true)
        };
        assert!(!escape_in_a_field(&typed));
    }
}
