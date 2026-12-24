//! Whether a peer that asks to attach may (ADR 0312, section 4): it speaks a version the host
//! does, names the host's state directory, does not descend from the host's `claude`, and runs
//! oso's own code. The same user is the socket's own check, at every accept.
//!
//! Must not depend on: `serve`; it judges one connection, and changes nothing.
//!
//! - A peer that only looks (step 6a) is judged so too, but for the state directory: an oso of
//!   any state directory may see what a host is, as `session-hosts` lists them all. It must
//!   speak a version with looks.
//! - On macOS the peer's code is judged on the running process by its audit token: signed by
//!   the certificate that signed the host. A host signed ad hoc has none: the peer must then run
//!   the oso executable the host was told at its start, and that file must be changeable by the
//!   person and root alone, as must every directory on the way to it (ADR 0133, Q3).
//! - Elsewhere no peer is proven yet, and none attaches: Linux's proof comes with its step.
//! - oso proves its host the same way, from the other end (`attach`, step 4).

use std::path::{Path, PathBuf};

use oso_platform::control::ControlStream;

use crate::wire::{Attach, LOOKS_FROM, Refusal, StateDir, common_version};

/// Why a peer does not prove to run oso's code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unproven {
    /// The file its program started from was replaced or removed since: what it runs cannot be
    /// checked, so it may be anyone's.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(dead_code, reason = "a peer is judged on macOS alone")
    )]
    Replaced,
    /// It runs another program, or none the system names.
    Other,
}

/// Who signed this process, which a peer is judged against.
#[cfg(target_os = "macos")]
pub(crate) type Own = oso_platform::signature::Signer;
/// No peer is proven elsewhere, so there is nothing to know.
#[cfg(not(target_os = "macos"))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Own;

/// Who signed this process, or `None` if that cannot be read. Read once and before a peer waits:
/// it can take long where the program's folder holds many files (`signature::peer`).
#[cfg(target_os = "macos")]
pub(crate) fn own() -> Option<Own> {
    oso_platform::signature::own_signer().ok()
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn own() -> Option<Own> {
    Some(Own)
}

/// What a peer must match: the host's start, as its first owner gave it.
#[derive(Debug, Clone)]
pub(crate) struct Expected {
    /// oso's executable, which an ad hoc peer must run.
    pub(crate) oso: PathBuf,
    /// `claude`'s process ID, which the host holds unreaped, so no other process has it.
    pub(crate) claude: u32,
    pub(crate) state_dir: StateDir,
    /// Who signed the host.
    pub(crate) own: Own,
}

/// The version the host and the peer of `stream`, whose hello is `attach`, speak, or why it is
/// refused. The cheap checks come first.
pub(crate) fn judge(
    stream: &ControlStream,
    attach: &Attach,
    expected: &Expected,
) -> Result<u32, Refusal> {
    let version = common_version(attach.versions).ok_or(Refusal::Version)?;
    if attach.state_dir != expected.state_dir {
        return Err(Refusal::StateDir);
    }
    if stream.peer().descends_from(expected.claude) {
        return Err(Refusal::Unverified);
    }
    runs(stream, &expected.oso, expected.own).map_err(|_| Refusal::Unverified)?;
    Ok(version)
}

/// The version the host and the peer of `stream`, which looks speaking `versions`, share, or why
/// it is refused: as [`judge`], but for the state directory, and in a version with looks.
pub(crate) fn judge_look(
    stream: &ControlStream,
    versions: (u32, u32),
    expected: &Expected,
) -> Result<u32, Refusal> {
    let version = common_version(versions)
        .filter(|version| *version >= LOOKS_FROM)
        .ok_or(Refusal::Version)?;
    if stream.peer().descends_from(expected.claude) {
        return Err(Refusal::Unverified);
    }
    runs(stream, &expected.oso, expected.own).map_err(|_| Refusal::Unverified)?;
    Ok(version)
}

/// Whether the peer of `stream` runs `program`, oso's code: signed by `own`, as this process is,
/// or, signed ad hoc, that very file, which only the person and root can change. The host judges
/// oso so; oso judges its host so (`attach`).
#[cfg(target_os = "macos")]
pub(crate) fn runs(stream: &ControlStream, program: &Path, own: Own) -> Result<(), Unproven> {
    use std::os::fd::AsFd as _;

    use oso_platform::signature::{SignatureError, Signer, check_peer_signed_like_this_app};
    check_peer_signed_like_this_app(stream.as_fd(), program, own).map_err(|why| match why {
        SignatureError::ProgramReplaced => Unproven::Replaced,
        _ => Unproven::Other,
    })?;
    // Signed ad hoc, the peer was judged by its program's path alone: that file must be one no
    // one else could have put there.
    if own == Signer::AdHoc && !kept_by_the_person(program) {
        return Err(Unproven::Other);
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn runs(_stream: &ControlStream, _program: &Path, _own: Own) -> Result<(), Unproven> {
    Err(Unproven::Other)
}

/// Whether only the person and root can change `path` and the way to it.
#[cfg(target_os = "macos")]
fn kept_by_the_person(path: &Path) -> bool {
    use oso_platform::privacy::{Writers, who_can_change};
    who_can_change(path)
        .is_ok_and(|who| matches!((who.file, who.way), (Writers::Nobody, Writers::Nobody)))
}
