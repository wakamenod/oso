//! The observer of a page's DevTools messages (ADR 0206, "The crates"), registered with a page
//! when oso first asks it something: it takes the answers to oso's own messages, by their id,
//! copies each at most the bytes oso asked it with, never past `devtools::MAX_ANSWER`, and
//! tells oso. A longer answer is refused by the length CEF gives, before any of it is copied.
//! Events and other messages are left to CEF.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::{c_int, c_void};

use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_dev_tools_message_observer_t, cef_dev_tools_message_observer_t,
};

/// Makes the observer, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_dev_tools_message_observer_t {
    leak(
        cef_dev_tools_message_observer_t {
            base: super::base::<cef_dev_tools_message_observer_t>(),
            on_dev_tools_message: Some(on_dev_tools_message),
            on_dev_tools_method_result: Some(on_dev_tools_method_result),
            on_dev_tools_event: None,
            on_dev_tools_agent_attached: None,
            on_dev_tools_agent_detached: None,
        },
        hooks,
    )
}

/// A message of the page's DevTools, before CEF reads it. CEF tells oso the answers to its own
/// messages, but not those sent into a frame's session, a frame in a process of its own (ADR
/// 0313, "Find in frames"): such an answer, to a message oso awaits, is told here as
/// `Event::Answered`, bounded as the others are. Anything else is left to CEF, as before: only
/// the last bytes of a message are looked at unless it names a session.
unsafe extern "C" fn on_dev_tools_message(
    this: *mut _cef_dev_tools_message_observer_t,
    browser: *mut _cef_browser_t,
    message: *const c_void,
    size: usize,
) -> c_int {
    // SAFETY: CEF calls it on the observer `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return 0;
    };
    if message.is_null() || size > crate::devtools::MAX_ANSWER {
        return 0;
    }
    // SAFETY: CEF gives `size` bytes at `message`, valid during this call, not null, and at
    // most `MAX_ANSWER`; nothing keeps the slice past it.
    let bytes = unsafe { std::slice::from_raw_parts(message.cast::<u8>(), size) };
    // Safe from here: what the bytes say, read only if they end naming a session.
    let Some((id, said)) = crate::devtools::session_answer(bytes) else {
        return 0;
    };
    let most = {
        let mut pages = hooks.pages();
        let at = (pages.asked.iter()).position(|&(asked, of, _)| (asked, of) == (page, id));
        at.map(|at| pages.asked.remove(at).2)
    };
    let Some(most) = most else {
        return 0;
    };
    let answer = said.and_then(|result| {
        if result.len() > most {
            Err(format!(
                "the page's answer of {} bytes is past the bound",
                result.len()
            ))
        } else {
            Ok(result.into_owned())
        }
    });
    (hooks.events)(Event::Answered {
        page,
        id: id.unsigned_abs(),
        answer,
    });
    1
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
    let most = {
        let mut pages = hooks.pages();
        let at = (pages.asked.iter()).position(|&(asked, of, _)| (asked, of) == (page, id));
        // In order: the oldest of a page is the first dropped past `MOST_ASKED`.
        at.map(|at| pages.asked.remove(at).2)
    };
    let Some(most) = most else {
        return;
    };
    // SAFETY: CEF gives `size` bytes at `result`, valid during this call.
    let answer = unsafe { answer_of(success != 0, result.cast::<u8>(), size, most) };
    (hooks.events)(Event::Answered {
        page,
        id: id.unsigned_abs(),
        answer,
    });
}

/// The answer CEF gave, `size` bytes at `result`, copied if it came, is there, and is at most
/// `most` bytes long; else why there is none. The length is judged first: a longer answer is
/// not read.
///
/// # Safety
///
/// If `succeeded`, `result` is not null and `size` is at most `most`, `result` must be valid
/// for reads of `size` bytes.
unsafe fn answer_of(
    succeeded: bool,
    result: *const u8,
    size: usize,
    most: usize,
) -> Result<Vec<u8>, String> {
    if !succeeded {
        return Err("the page gave no answer".to_owned());
    }
    if result.is_null() || size > most {
        return Err(format!(
            "the page's answer of {size} bytes is past the bound"
        ));
    }
    // SAFETY: the caller gives `size` bytes at `result`, which are copied here.
    Ok(unsafe { std::slice::from_raw_parts(result, size) }.to_vec())
}

#[cfg(test)]
mod tests {
    use super::answer_of;

    #[test]
    fn an_answer_past_its_bound_is_refused_by_its_length_unread() {
        let bytes = [b'{', b'}'];
        // SAFETY: `bytes` holds the 2 bytes given.
        let read = unsafe { answer_of(true, bytes.as_ptr(), 2, 2) };
        assert_eq!(read, Ok(b"{}".to_vec()));
        // SAFETY: the length is past the bound, so nothing at the pointer is read: a dangling
        // one, and a length no allocation could hold, are not touched.
        let long = unsafe { answer_of(true, std::ptr::dangling(), usize::MAX, 4 << 10) };
        assert!(long.is_err_and(|why| why.contains("past the bound")));
        // SAFETY: as above, one byte past a small bound.
        let over = unsafe { answer_of(true, std::ptr::dangling(), (4 << 10) + 1, 4 << 10) };
        assert!(over.is_err());
        // SAFETY: a failed or empty answer is not read.
        assert!(unsafe { answer_of(false, bytes.as_ptr(), 2, 2) }.is_err());
        // SAFETY: as above.
        assert!(unsafe { answer_of(true, std::ptr::null(), 0, 2) }.is_err());
    }
}
