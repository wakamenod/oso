//! Shutting the calling process into the system's sandbox, for good: the view helper does so
//! before it reads a byte of a picture or a PDF (ADR 0231, ADR 0251), and a session's host once
//! its `claude` runs (ADR 0312).
//!
//! Must not depend on: any other module; it only asks the system.
//!
//! - On macOS, [`enter`] calls `sandbox_init` with one of three profiles. Pictures get the named
//!   profile `pure-computation`. PDFs get [`FONTS_PROFILE`], which also reads the system's fonts,
//!   as a PDF's text in a font it does not embed is drawn with them (step 5). After either, the
//!   process cannot open other files, reach the network or start processes; it can still use
//!   the descriptors it holds. A session's host gets [`SESSION_HOST_PROFILE`] once it has
//!   started its `claude` (ADR 0312): it may still read, take connections on the socket it
//!   bound, check who connected and signal its `claude`'s process group, but writes, starts
//!   and reaches the network nothing. It cannot be undone.
//! - On Linux, on x86_64 and aarch64, [`enter`] installs a seccomp allowlist for
//!   [`Profile::PureComputation`] (`linux`, built by `filter`): the process can use the
//!   descriptors it holds and memory, and nothing else. A call off the list ends it. Its size
//!   and times are then asked of a file by its descriptor alone, with
//!   [`file_meta::stat_open`](crate::file_meta::stat_open): the standard library's `metadata`
//!   asks `statx`, which the filter refuses. [`Profile::Fonts`] is not there, as PDFs are not,
//!   nor [`Profile::SessionHost`], as session hosts are not yet (ADR 0312, step 8).
//! - On Windows a process cannot shut itself in: `process::spawn_sandboxed` starts the helper
//!   in an AppContainer, with mitigations, in a job. There [`enter`] changes nothing and only
//!   checks all of it (`windows`), each check by name in [`checks`]; it fails if any does not
//!   pass. [`Profile::Fonts`] and [`Profile::SessionHost`] are not there, as PDFs and session
//!   hosts are not.
//! - Elsewhere there is no sandbox yet (ADR 0251), and [`enter`] fails. A caller fails closed:
//!   what needed the sandbox does not run.

#[cfg(any(
    test,
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
))]
mod filter;
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod linux;
#[cfg(windows)]
mod windows;

use std::io;

/// Whether [`enter`] can shut this process in on this system, with
/// [`Profile::PureComputation`]: whether oso starts the view helper here. On Windows oso starts
/// it in its sandbox and [`enter`] checks that sandbox (ADR 0251, step 9c-3). Linux and Windows
/// count on x86_64 and aarch64, the architectures their sandboxes are written and built for.
pub const SUPPORTED: bool = cfg!(any(
    target_os = "macos",
    all(
        any(target_os = "linux", target_os = "windows"),
        any(target_arch = "x86_64", target_arch = "aarch64")
    )
));

/// Which sandbox a process enters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Profile {
    /// The system's `pure-computation`: no file, no network, no process.
    PureComputation,
    /// [`FONTS_PROFILE`]: as `pure-computation`, but the system's fonts may be read.
    Fonts,
    /// [`SESSION_HOST_PROFILE`]: a session's host, once its `claude` runs (ADR 0312). macOS
    /// only.
    SessionHost,
}

/// The PDF helper's profile (ADR 0231, step 5): everything is denied but reading the fonts
/// macOS and its administrator installed, and what CoreGraphics looks at to find a PDF's
/// standard fonts: the directory of ATS's resources, whose files are not read, and the metadata
/// of ApplicationServices' files. No path in the person's home, no fonts macOS downloads on
/// demand, no service by name, no network, no process and no write. Measured by drawing PDFs
/// whose text is in fonts they do not embed: drawn as without a sandbox.
pub const FONTS_PROFILE: &str = r#"(version 1)
(deny default)
(allow file-read*
       (subpath "/System/Library/Fonts")
       (subpath "/Library/Fonts")
       (literal "/System/Library/Frameworks/ApplicationServices.framework/Versions/A/Frameworks/ATS.framework/Versions/A/Resources"))
(allow file-read-metadata
       (subpath "/System/Library/Frameworks/ApplicationServices.framework"))
"#;

/// A session's host's profile (ADR 0312, measured in its P0 on the Mac mini), entered once
/// the host has bound its socket and started its one `claude`, which, started before, is not
/// shut in. Everything is denied but:
///
/// - reading files and the system's settings, and what the Security framework needs to judge
///   a peer's code: Mach services, shared memory to read and other processes' information;
/// - taking connections on the Unix socket it bound, and the sockets those make;
/// - signalling other processes, as it stops its `claude` with what that started, by its
///   process group. `(target children)` reaches only its own children, not their children
///   in the group, so `(target others)` is allowed too (ADR 0312, step 1 as built); the
///   system still lets a process signal only its own user's.
///
/// So it writes no file (not even to remove its own socket, which the next instance to bind
/// there removes as stale), starts no process and reaches no network.
pub const SESSION_HOST_PROFILE: &str = r#"(version 1)
(deny default)
(allow file-read*)
(allow sysctl-read)
(allow mach-lookup)
(allow ipc-posix-shm-read*)
(allow process-info*)
(allow signal (target children))
(allow signal (target others))
(allow network-inbound (local unix-socket))
(allow system-socket)
"#;

/// Shuts this process into `profile`. Load what it needs from files first: after this,
/// opening a file outside what the profile allows fails.
///
/// # Errors
///
/// If the system has no sandbox oso uses ([`SUPPORTED`] is false), or it refused; the process
/// must then not go on with what needed the sandbox.
pub fn enter(profile: Profile) -> io::Result<()> {
    imp::enter(profile)
}

/// Each of Windows' checks by name, and whether this process passes it, as [`enter`] reads
/// them: the token, the job and each mitigation.
#[cfg(windows)]
pub fn checks() -> Vec<(&'static str, bool)> {
    windows::checks()
}

/// The names of this process's token's security attributes on Windows, where [`enter`] looks
/// for the one that marks a less privileged AppContainer; or where reading them stopped. Every
/// pointer in what the system wrote is checked to lie inside it first.
///
/// # Errors
///
/// If the token gives none, or what it gives does not read so: which step stopped.
#[cfg(windows)]
pub fn token_attributes() -> Result<Vec<String>, &'static str> {
    windows::token_attributes()
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{CStr, CString, c_char, c_int};
    use std::io;

    use super::{FONTS_PROFILE, Profile, SESSION_HOST_PROFILE};

    /// `SANDBOX_NAMED` from `<sandbox.h>`: the profile is a built-in one, by name.
    const SANDBOX_NAMED: u64 = 0x0001;

    /// No flag: the profile is the text of one.
    const SANDBOX_TEXT: u64 = 0;

    // In libSystem (`libsystem_sandbox`), which every program links.
    unsafe extern "C" {
        fn sandbox_init(profile: *const c_char, flags: u64, errorbuf: *mut *mut c_char) -> c_int;
        fn sandbox_free_error(errorbuf: *mut c_char);
    }

    pub(super) fn enter(profile: Profile) -> io::Result<()> {
        let (text, flags) = match profile {
            Profile::PureComputation => (CString::from(c"pure-computation"), SANDBOX_NAMED),
            Profile::Fonts => (
                CString::new(FONTS_PROFILE).map_err(|_| io::ErrorKind::InvalidInput)?,
                SANDBOX_TEXT,
            ),
            Profile::SessionHost => (
                CString::new(SESSION_HOST_PROFILE).map_err(|_| io::ErrorKind::InvalidInput)?,
                SANDBOX_TEXT,
            ),
        };
        let mut error: *mut c_char = std::ptr::null_mut();
        // SAFETY: the profile is a NUL-terminated string that outlives the call, and `error` is
        // a local the call may set to a string it allocated, freed below.
        let done = unsafe { sandbox_init(text.as_ptr(), flags, &raw mut error) };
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

#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
mod imp {
    use std::io;

    use super::Profile;

    pub(super) fn enter(profile: Profile) -> io::Result<()> {
        match profile {
            Profile::PureComputation => super::linux::enter(),
            Profile::Fonts => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "PDFs have no sandbox on Linux",
            )),
            Profile::SessionHost => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "session hosts have no sandbox on Linux yet",
            )),
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::io;

    use super::Profile;

    pub(super) fn enter(profile: Profile) -> io::Result<()> {
        match profile {
            Profile::PureComputation => super::windows::enter(),
            Profile::Fonts => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "PDFs have no sandbox on Windows",
            )),
            Profile::SessionHost => Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "session hosts have no sandbox on Windows",
            )),
        }
    }
}

#[cfg(not(any(
    target_os = "macos",
    all(
        target_os = "linux",
        any(target_arch = "x86_64", target_arch = "aarch64")
    ),
    windows
)))]
mod imp {
    use std::io;

    use super::Profile;

    pub(super) fn enter(_profile: Profile) -> io::Result<()> {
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
    #[cfg(not(any(
        target_os = "macos",
        all(
            any(target_os = "linux", target_os = "windows"),
            any(target_arch = "x86_64", target_arch = "aarch64")
        )
    )))]
    #[test]
    fn there_is_no_sandbox_here_and_entering_fails() {
        const { assert!(!super::SUPPORTED) };
        assert!(super::enter(super::Profile::PureComputation).is_err());
        assert!(super::enter(super::Profile::Fonts).is_err());
        assert!(super::enter(super::Profile::SessionHost).is_err());
    }

    /// On Windows oso starts the helper in its sandbox, and this process, a test's, is not in
    /// one: entering checks, and refuses.
    #[cfg(all(windows, any(target_arch = "x86_64", target_arch = "aarch64")))]
    #[test]
    fn on_windows_the_helper_is_started_and_entering_outside_its_sandbox_fails() {
        const { assert!(super::SUPPORTED) };
        assert!(super::enter(super::Profile::PureComputation).is_err());
        assert!(super::enter(super::Profile::Fonts).is_err());
    }
}
