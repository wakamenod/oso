//! Ending this process at once, for a helper that must not outlive the one it serves (ADR 0357).
//!
//! Must not depend on: `control` or `text`, or why the process ends.

/// Ends this process now with `code`, whatever its threads wait for. Nothing left to do at its end
/// is run: no handler of a library's, which could wait for a call that hangs, no destructor and
/// no flush.
///
/// Only for a process with nothing left to flush or clean up: today `oso-device-helper` alone.
/// Never for oso itself, which has buffers, sessions and children to look after.
pub fn end_now(code: i32) -> ! {
    // SAFETY: `_exit` takes any number, touches no memory of ours and does not return.
    unsafe { libc::_exit(code) }
}
