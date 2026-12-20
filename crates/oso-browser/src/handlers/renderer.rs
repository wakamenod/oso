//! A page's renderer that ends (ADR 0206, "Where CEF lives", B1d): CEF says so
//! (`OnRenderProcessTerminated`), and oso is told why, in words, and the code; the browser
//! process, and oso, go on.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;

use super::{Event, Hooks, data, give_back, id_of, navigation};
use crate::capi::{_cef_request_handler_t, cef_browser_t, cef_string_t, cef_termination_status_t};

/// Tells oso that the page's renderer ended, and why; a browser that is no page's is ignored.
pub(super) unsafe extern "C" fn on_render_process_terminated(
    this: *mut _cef_request_handler_t,
    browser: *mut cef_browser_t,
    status: cef_termination_status_t,
    code: c_int,
    _: *const cef_string_t,
) {
    // SAFETY: CEF calls it on a request handler of a page's client, made with this data.
    let hooks: &Hooks = unsafe { data::<_, navigation::RequestData>(this) }.0;
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return;
    };
    super::dialogs::reset_chooser(hooks, page);
    (hooks.events)(Event::RendererGone {
        page,
        why: termination(status),
        code,
    });
}

/// Why a renderer ended, in words.
fn termination(status: cef_termination_status_t) -> &'static str {
    use crate::capi::{
        TS_ABNORMAL_TERMINATION, TS_EVICTED_FOR_MEMORY, TS_INTEGRITY_FAILURE, TS_LAUNCH_FAILED,
        TS_PROCESS_CRASHED, TS_PROCESS_OOM, TS_PROCESS_WAS_KILLED,
    };
    match status {
        TS_ABNORMAL_TERMINATION => "it ended abnormally",
        TS_PROCESS_WAS_KILLED => "it was killed",
        TS_PROCESS_CRASHED => "it crashed",
        TS_PROCESS_OOM => "it ran out of memory",
        TS_LAUNCH_FAILED => "it did not start",
        TS_INTEGRITY_FAILURE => "its code failed an integrity check",
        TS_EVICTED_FOR_MEMORY => "it was ended to free memory",
        _ => "for a reason CEF did not name",
    }
}

#[cfg(test)]
mod tests {
    use super::termination;
    use crate::capi::TS_PROCESS_CRASHED;

    #[test]
    fn a_renderer_s_end_is_said() {
        assert_eq!(termination(TS_PROCESS_CRASHED), "it crashed");
        assert_eq!(termination(99), "for a reason CEF did not name");
    }
}
