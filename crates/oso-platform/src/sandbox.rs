//! Shutting the calling process into the system's sandbox, for good: the view helper does so
//! before it reads a byte of a picture (ADR 0231).
//!
//! Must not depend on: any other module; it only asks the system.
//!
//! - On macOS, [`enter`] calls `sandbox_init` with the named profile `pure-computation`. After
//!   it the process cannot open files, reach the network or start processes; it can still use
//!   the descriptors it holds. It cannot be undone.
//! - Elsewhere there is no sandbox yet (ADR 0231, step 9), and [`enter`] fails. A caller fails
//!   closed: what needed the sandbox does not run.

use std::io;

/// Whether [`enter`] can shut this process in on this system.
pub const SUPPORTED: bool = cfg!(target_os = "macos");

/// Shuts this process into the sandbox. Load what it needs from files first: after this,
/// opening a file fails.
///
/// # Errors
///
/// If the system has no sandbox oso uses ([`SUPPORTED`] is false), or it refused; the process
/// must then not go on with what needed the sandbox.
pub fn enter() -> io::Result<()> {
    imp::enter()
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, c_char, c_int};
    use std::io;

    /// `SANDBOX_NAMED` from `<sandbox.h>`: the profile is a built-in one, by name.
    const SANDBOX_NAMED: u64 = 0x0001;

    // In libSystem (`libsystem_sandbox`), which every program links.
    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, errorbuf: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(errorbuf: *mut c_char);
    }

    pub(super) fn enter() -> io::Result<()> {
        let mut error: *mut c_char = std::ptr::null_mut();
        // SAFETY: the profile is a NUL-terminated name that outlives the call, and `error` is a
        // local the call may set to a string it allocated, freed below.
        let done =
            unsafe { sandbox_init(c"pure-computation".as_ptr(), SANDBOX_NAMED, &raw mut error) };
        if done == 0 {
            return Ok(());
        }
        let message = if error.is_null() {
            String::from("the system refused the sandbox")
        } else {
            // SAFETY: `sandbox_init` set `error` to a NUL-terminated string of its own, read
            // before it is freed, once, just below.
            let text = unsafe { CStr::from_ptr(error) }
                .to_string_lossy()
                .into_owned();
            // SAFETY: `error` came from `sandbox_init` and is freed only here.
            unsafe { sandbox_free_error(error) };
            text
        };
        Err(io::Error::new(io::ErrorKind::PermissionDenied, message))
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::io;

    pub(super) fn enter() -> io::Result<()> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "oso has no sandbox on this system yet",
        ))
    }
}

#[cfg(test)]
mod tests {
    /// What a sandboxed process can still do is checked in `tests/sandbox.rs`, in a child of
    /// its own, as entering cannot be undone.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn there_is_no_sandbox_here_and_entering_fails() {
        const { assert!(!super::SUPPORTED) };
        assert!(super::enter().is_err());
    }
}
