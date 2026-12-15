//! Whether a native session goes through a host, and which (ADR 0312, step 3b): until hosts are
//! on (step 7), a dev build's switch, `OSO_DEV_SESSION_HOST`, on macOS.
//!
//! Must not depend on: the stream or its threads; this reads the switch and finds the host's
//! executable, and starts nothing.
//!
//! - The switch is read on every platform, before the platform is asked, so that a dev build
//!   anywhere names it, as `just release-safety` checks; a release build has none.
//! - The host is the executable beside oso's own, `oso-session-host`; `session-hosts` and `oso
//!   hosts` prove every host by it, in every build.

use oso_platform::process::Executable;

/// Whether the dev switch that starts sessions through a host is on: `OSO_DEV_SESSION_HOST` is
/// `1`, in a dev build. It is read on every platform, before the platform is asked, so that a
/// dev build anywhere names the switch, as `just release-safety` checks; a release build has
/// none.
fn switched_on() -> bool {
    #[cfg(feature = "dev")]
    return std::env::var_os("OSO_DEV_SESSION_HOST").is_some_and(|on| on == "1");
    #[cfg(not(feature = "dev"))]
    false
}

/// Whether this oso attaches at its start the hosts an earlier one left (step 4b): a dev build
/// on macOS, while `OSO_DEV_SESSION_HOST` is `1`. Nothing is read from disk to say so.
pub fn may_attach() -> bool {
    switched_on() && cfg!(target_os = "macos")
}

/// The host to start sessions through, if any: in a dev build on macOS, while
/// `OSO_DEV_SESSION_HOST` is `1`, the host beside oso's executable.
pub fn wanted() -> Option<Executable> {
    #[cfg(target_os = "macos")]
    if switched_on() {
        let host = beside()?;
        std::fs::metadata(&host)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        return Executable::absolute(host).ok();
    }
    None
}

/// Where the host's executable is, beside oso's own, whether or not it is there: the program
/// a host must run to be proven, in every build (step 6b).
pub fn beside() -> Option<std::path::PathBuf> {
    let oso = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(oso.with_file_name("oso-session-host"))
}
