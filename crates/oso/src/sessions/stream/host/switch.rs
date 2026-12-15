//! Whether a native session goes through a host, and which (ADR 0312, step 3b; step 7a): on
//! macOS, a new session starts through one while `[sessions] host` is true, or in a dev build
//! while `OSO_DEV_SESSION_HOST` is `1`; every build attaches the hosts its state directory's
//! osos left, whatever the key says (the author's Q1 (a), 2026-12-15).
//!
//! Must not depend on: the stream or its threads; this reads the switch and finds the host's
//! executable, and starts nothing.
//!
//! - The switch is read on every platform, before the platform is asked, so that a dev build
//!   anywhere names it, as `just release-safety` checks; a release build has none. Until step
//!   7b, it stands for `[sessions] host = true` in a dev build.
//! - The key decides only what a new session starts through: a restart's new instance says
//!   whether it attaches before its configuration is read, and a host that runs loses nothing
//!   by being attached. With the key off, no host starts, so there is none to attach but one
//!   the person started before.
//! - Two more dev hooks serve end-to-end flows (step 7a): `OSO_DEV_HOST_ORPHAN_MS` asks each
//!   host this oso starts or attaches for a shorter orphan timeout, and `OSO_DEV_HOST_VERSIONS`
//!   makes the versions an attach and a look say. A release build has neither.
//! - The host is the executable beside oso's own, `oso-session-host`; `session-hosts` and `oso
//!   hosts` prove every host by it, in every build.

use oso_platform::process::Executable;
use oso_session_host::wire::VERSIONS;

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

/// The protocol's versions this oso says in an attach and a look: [`VERSIONS`], or in a dev
/// build those `OSO_DEV_HOST_VERSIONS` says as `A-B`, from 1, for a flow's skew (step 7a). A
/// value that does not read is ignored. A start says [`VERSIONS`] always.
pub fn versions() -> (u32, u32) {
    #[cfg(feature = "dev")]
    if let Some(versions) = (std::env::var("OSO_DEV_HOST_VERSIONS").ok())
        .as_deref()
        .and_then(dev_versions)
    {
        return versions;
    }
    VERSIONS
}

/// `A-B`, from 1, with `A` at most `B`.
#[cfg(feature = "dev")]
fn dev_versions(text: &str) -> Option<(u32, u32)> {
    let (low, high) = text.split_once('-')?;
    let (low, high) = (low.parse().ok()?, high.parse().ok()?);
    (1 <= low && low <= high).then_some((low, high))
}

/// In a dev build, the orphan timeout in milliseconds `OSO_DEV_HOST_ORPHAN_MS` says, which this
/// oso asks each host it starts or attaches for (step 7a): a host takes it only to shorten its
/// own, and only from its owner. Not for a host of version 1, which does not read it.
pub fn orphan_ms() -> Option<u64> {
    #[cfg(feature = "dev")]
    return std::env::var("OSO_DEV_HOST_ORPHAN_MS").ok()?.parse().ok();
    #[cfg(not(feature = "dev"))]
    None
}

/// In a dev build, how long the look for the hosts to attach waits first, as
/// `OSO_DEV_HOST_ATTACH_DELAY_MS` says: a flow sends while a session is being attached ("A send
/// while a session is being attached, as amended"). A release build waits for nothing.
pub fn attach_delay() -> Option<std::time::Duration> {
    #[cfg(feature = "dev")]
    return (std::env::var("OSO_DEV_HOST_ATTACH_DELAY_MS")
        .ok()?
        .parse()
        .ok())
    .map(std::time::Duration::from_millis);
    #[cfg(not(feature = "dev"))]
    None
}

/// Whether this oso attaches, at its start and through `oso-restart`, the hosts its state
/// directory's osos left (step 4b, step 5): on macOS, in every build. Nothing is read from disk
/// to say so: the thread that attaches finds whether the host is beside oso ([`present`]).
pub fn may_attach() -> bool {
    cfg!(target_os = "macos")
}

/// The host to start a new session through, if any: the one [`present`] finds, while `on`,
/// `[sessions] host`, says so, or the dev switch is on.
pub fn wanted(on: bool) -> Option<Executable> {
    if on || switched_on() { present() } else { None }
}

/// The host beside oso's executable, on macOS, if it is there: what a new session starts
/// through, and what the hosts attached are proven to run. Reads the disk.
pub fn present() -> Option<Executable> {
    #[cfg(target_os = "macos")]
    {
        let host = beside()?;
        std::fs::metadata(&host)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        Executable::absolute(host).ok()
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// Where the host's executable is, beside oso's own, whether or not it is there: the program
/// a host must run to be proven, in every build (step 6b).
pub fn beside() -> Option<std::path::PathBuf> {
    let oso = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(oso.with_file_name("oso-session-host"))
}
