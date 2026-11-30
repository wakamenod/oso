//! A task that keeps CEF's pump from waiting (ADR 0206, B2): one call of
//! `cef_do_message_loop_work` runs CEF's external pump, which works until its next task is more
//! than 10 ms away. With no task at all, CEF counts the next as due now, so the call works on
//! with nothing to do until those 10 ms have passed: about one call in a hundred took 10.0 ms
//! (B1d, E4). A task always waiting an hour ahead on the main thread makes such a call end at
//! once. When it runs, it waits again.
//!
//! Must not depend on: `runtime`, which posts it once CEF has started.

use std::ffi::c_int;

use super::{data, leak};
use crate::capi::{_cef_task_t, TID_UI, cef_task_t};
use crate::table::Table;

/// How far ahead the task waits: far past CEF's 10 ms, and rarely run.
pub(crate) const FAR_MS: i64 = 60 * 60 * 1000;

/// Makes the task, for good, over the functions it posts itself again with.
pub(crate) fn make(table: &'static Table) -> *mut cef_task_t {
    leak(
        cef_task_t {
            base: super::base::<cef_task_t>(),
            execute: Some(execute),
        },
        table,
    )
}

/// Posts `task` to wait [`FAR_MS`] on the main thread. False if CEF refused it.
///
/// # Safety
///
/// CEF has started and not ended, and `task` came from [`make`] with `table`.
pub(crate) unsafe fn post(table: &Table, task: *mut cef_task_t) -> bool {
    // SAFETY: the caller's promise; the task lives for good, so CEF's references cost nothing.
    let posted: c_int = unsafe { (table.post_delayed_task)(TID_UI, task, FAR_MS) };
    posted != 0
}

unsafe extern "C" fn execute(this: *mut _cef_task_t) {
    // SAFETY: CEF calls this on the task `make` made, with the table as its data.
    let table: &'static Table = unsafe { data::<_, &'static Table>(this) };
    // SAFETY: CEF runs it, so it has started; `this` is the task `make` made. Refused only
    // while CEF ends, when no call waits any more.
    let _ = unsafe { post(table, this) };
}
