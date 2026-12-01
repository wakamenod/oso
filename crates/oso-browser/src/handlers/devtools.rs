//! The observer of a page's DevTools messages (ADR 0206, "The crates"), registered with a page
//! when oso first asks it something: it takes the answers to oso's own messages, by their id,
//! copies each at most `devtools::MAX_ANSWER` bytes, and tells oso. Events and other messages
//! are left to CEF.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::{c_int, c_void};

use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_dev_tools_message_observer_t, cef_dev_tools_message_observer_t,
};
use crate::devtools::MAX_ANSWER;

/// Makes the observer, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_dev_tools_message_observer_t {
    leak(
        cef_dev_tools_message_observer_t {
            base: super::base::<cef_dev_tools_message_observer_t>(),
            on_dev_tools_message: None,
            on_dev_tools_method_result: Some(on_dev_tools_method_result),
            on_dev_tools_event: None,
            on_dev_tools_agent_attached: None,
            on_dev_tools_agent_detached: None,
        },
        hooks,
    )
}

/// The answer to a message: oso's are told, with their bytes, or why there are none.
unsafe extern "C" fn on_dev_tools_method_result(
    this: *mut _cef_dev_tools_message_observer_t,
    browser: *mut _cef_browser_t,
    id: c_int,
    success: c_int,
    result: *const c_void,
    size: usize,
) {
    // SAFETY: CEF calls it on the observer `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return;
    };
    let ours = {
        let mut pages = hooks.pages();
        let at = (pages.asked.iter()).position(|&asked| asked == (page, id));
        // In order: the oldest of a page is the first dropped past `MOST_ASKED`.
        at.map(|at| pages.asked.remove(at)).is_some()
    };
    if !ours {
        return;
    }
    let answer = if success == 0 {
        Err("the page gave no answer".to_owned())
    } else if result.is_null() || size > MAX_ANSWER {
        Err(format!(
            "the page's answer of {size} bytes is past the bound"
        ))
    } else {
        // SAFETY: CEF gives `size` bytes at `result`, valid during this call, which copies them.
        Ok(unsafe { std::slice::from_raw_parts(result.cast::<u8>(), size) }.to_vec())
    };
    (hooks.events)(Event::Answered {
        page,
        id: id.unsigned_abs(),
        answer,
    });
}
