//! Network prediction off for a whole profile (ADR 0206, "A listed file in a page: `W`"):
//! Chromium's `net.network_prediction_options` set to never, on the global request context
//! once it is ready and on each agent's. So no page resolves or connects to a link's host ahead
//! of a click, and speculation rules' prefetch and prerender, whose requests may come with no
//! page's browser, never start. CEF sets it only for a whole request context, so ordinary pages
//! lose it too, and load a little slower for it.
//!
//! Must not depend on: `runtime`; the handlers set it as each context becomes ready.

use std::ffi::c_int;

use crate::capi::{_cef_preference_manager_t, cef_request_context_t, cef_string_t};
use crate::strings::{self, CefText};
use crate::table::Table;

/// The preference that says when Chromium predicts.
const PREFERENCE: &str = "net.network_prediction_options";
/// Chromium's `NETWORK_PREDICTION_NEVER`.
const NEVER: c_int = 2;

/// Sets `context`'s network prediction to never; why not, if it could not.
///
/// # Safety
///
/// `context` is null or a valid request context of CEF's, on CEF's UI thread.
pub(crate) unsafe fn turn_off(
    table: &Table,
    context: *mut cef_request_context_t,
) -> Result<(), String> {
    // A request context's first field is its preference manager.
    let manager = context.cast::<_cef_preference_manager_t>();
    // SAFETY: the caller's promise.
    let methods = unsafe { manager.as_ref() }.ok_or("no request context")?;
    let (Some(can_set), Some(set)) = (methods.can_set_preference, methods.set_preference) else {
        return Err("no preferences".to_owned());
    };
    let name = CefText::new(PREFERENCE);
    // SAFETY: a valid manager's own function, on the UI thread; the name lives over the call.
    if unsafe { can_set(manager, &name.as_cef()) } == 0 {
        return Err(format!("{PREFERENCE} cannot be set"));
    }
    // SAFETY: CEF's function, which gives a new value with a reference.
    let value = unsafe { (table.value_create)() };
    // SAFETY: a valid value of CEF's, or null.
    let Some(set_int) = unsafe { value.as_ref() }.and_then(|value| value.set_int) else {
        // SAFETY: null or the value's reference, used no more.
        unsafe { super::give_back(value) };
        return Err("no value".to_owned());
    };
    // SAFETY: the value's own function, on it.
    unsafe { set_int(value, NEVER) };
    // SAFETY: all zeros is an empty string.
    let mut error: cef_string_t = unsafe { std::mem::zeroed() };
    // SAFETY: as above; the value's reference goes to CEF with it, and the error is a string
    // CEF may write, cleared below.
    let done = unsafe { set(manager, &name.as_cef(), value, &mut error) };
    // SAFETY: a string CEF wrote or left empty.
    let said = unsafe { strings::read(&error) };
    // SAFETY: as above, cleared once.
    unsafe { (table.string_clear)(&mut error) };
    if done == 0 {
        return Err(format!("{PREFERENCE} was not set: {said}"));
    }
    Ok(())
}
