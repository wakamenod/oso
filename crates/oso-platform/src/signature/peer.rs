//! Whether the process at the other end of a Unix socket runs code signed as this app is, judged
//! on the running process, not on the file its path names (ADR 0312): a session's host and oso
//! check each other with it before either trusts the other. The system gives the peer's audit
//! token, which names that one process and not a later one with its ID; the code it runs is
//! looked up by that token and checked against the certificate that signed this process. A
//! process signed ad hoc has no certificate to compare: the peer's code need then only be valid,
//! and run the program the caller names, by its path. The check proves that the peer runs oso's
//! own code, so that it does only what oso does. It is no boundary against code that runs as
//! the person and can inject into a process, which the hardened runtime refuses for a signed
//! build.
//!
//! Must not depend on: anything but its parent's bindings.

use std::ffi::{c_long, c_void};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::ptr;

use super::{
    Cf, FILE_GONE, OsStatus, REQUIREMENT_FAILED, STATIC_CODE_CHANGED, SignatureError, Signer,
    UNSIGNED, requirement,
};

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecGuestAttributeAudit: *const c_void;
    fn SecCodeCopyGuestWithAttributes(
        host: *const c_void,
        attributes: *const c_void,
        flags: u32,
        guest: *mut *const c_void,
    ) -> OsStatus;
    fn SecCodeCheckValidity(
        code: *const c_void,
        flags: u32,
        requirement: *const c_void,
    ) -> OsStatus;
}

// CoreFoundation, which every macOS program links. The callbacks are structures the dictionary
// only needs the address of: `CFDictionaryKeyCallBacks` is a version and five functions,
// `CFDictionaryValueCallBacks` a version and four.
unsafe extern "C" {
    static kCFTypeDictionaryKeyCallBacks: [*const c_void; 6];
    static kCFTypeDictionaryValueCallBacks: [*const c_void; 5];
    fn CFDataCreate(allocator: *const c_void, bytes: *const u8, length: c_long) -> *const c_void;
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: c_long,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
}

/// The words of an `audit_token_t`.
const TOKEN_WORDS: usize = 8;
/// The word of an audit token that holds the process's ID (`audit_token_to_pid`).
const TOKEN_PID: usize = 5;

/// Checks that the process at the other end of `socket`, a connected Unix socket, runs code
/// validly signed by the certificate that signed this process. If this process is signed ad
/// hoc, the peer's code need only be valid, and its program must be `executable`, as the
/// system names the program the peer runs. `own` is who signed this process
/// ([`own_signer`](super::own_signer)), which the caller reads before a peer waits for it: the
/// system lists the whole folder of the program to find that out, and again for the peer's.
/// Asks the Security framework, so never on the UI thread.
///
/// # Errors
///
/// What is wrong, as a [`SignatureError`]: [`SignatureError::PeerUnknown`] when the system
/// names no process for the other end, [`SignatureError::OtherProgram`] when an ad hoc peer
/// runs another program than `executable`, and [`SignatureError::ProgramReplaced`] when the
/// file the peer started from is no longer the code it runs.
pub fn check_peer_signed_like_this_app(
    socket: BorrowedFd<'_>,
    executable: &Path,
    own: Signer,
) -> Result<(), SignatureError> {
    let token = audit_token(socket).ok_or(SignatureError::PeerUnknown)?;
    let code = guest(&token)?;
    let Signer::Certificate { sha1, .. } = own else {
        // Read the program first: the check of the code below, by the token, fails if the
        // process the token names has gone, so a process that took its ID since is not judged.
        let program = program(token[TOKEN_PID]).ok_or(SignatureError::PeerUnknown)?;
        valid(&code, None)?;
        return if same_program(&program, executable) {
            Ok(())
        } else {
            Err(SignatureError::OtherProgram)
        };
    };
    let requirement = requirement(&sha1).map_err(SignatureError::OwnUnreadable)?;
    valid(&code, Some(&requirement))
}

/// The audit token of the process at the other end of `socket`.
fn audit_token(socket: BorrowedFd<'_>) -> Option<[u32; TOKEN_WORDS]> {
    let mut token = [0_u32; TOKEN_WORDS];
    let size = std::mem::size_of_val(&token);
    let mut length = libc::socklen_t::try_from(size).ok()?;
    // SAFETY: the descriptor is borrowed for the call; `token` and `length` are initialized
    // locals that outlive it, and `length` holds the size of `token`, so the system writes
    // within it.
    let status = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_LOCAL,
            libc::LOCAL_PEERTOKEN,
            token.as_mut_ptr().cast(),
            &raw mut length,
        )
    };
    (status == 0 && usize::try_from(length).ok() == Some(size)).then_some(token)
}

/// The code the process `token` names runs, as the system has it while it runs.
fn guest(token: &[u32; TOKEN_WORDS]) -> Result<Cf, SignatureError> {
    let bytes = token.as_ptr().cast::<u8>();
    let length =
        c_long::try_from(std::mem::size_of_val(token)).map_err(|_| SignatureError::PeerUnknown)?;
    // SAFETY: `token` is valid for `length` bytes during the call, which copies them; the data
    // is owned by `Cf`.
    let data = Cf::new(unsafe { CFDataCreate(ptr::null(), bytes, length) })
        .ok_or(SignatureError::PeerUnknown)?;
    // SAFETY: the attribute's key is the framework's constant, read once here.
    let key = unsafe { kSecGuestAttributeAudit };
    let keys = [key];
    let values = [data.0.as_ptr().cast_const()];
    // SAFETY: `keys` and `values` hold one live object each for the call; the callbacks are
    // CoreFoundation's own for CF objects, so the dictionary retains both; it is owned by `Cf`.
    let attributes = Cf::new(unsafe {
        CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        )
    })
    .ok_or(SignatureError::PeerUnknown)?;
    let mut code = ptr::null();
    // SAFETY: `attributes` is a live dictionary; a null host asks the system for the guest;
    // the code object written to `code` is owned by `Cf`.
    let status = unsafe {
        SecCodeCopyGuestWithAttributes(ptr::null(), attributes.0.as_ptr(), 0, &raw mut code)
    };
    Cf::new(code).ok_or(if status == 0 {
        SignatureError::PeerUnknown
    } else {
        invalid(status)
    })
}

/// What a check of a running process's code says by `status`, when it is no verdict on who
/// signed it.
fn invalid(status: OsStatus) -> SignatureError {
    match status {
        STATIC_CODE_CHANGED | FILE_GONE => SignatureError::ProgramReplaced,
        status => SignatureError::Invalid(status),
    }
}

/// Checks `code`, a running process's, as valid and, if given, meeting `requirement`.
fn valid(code: &Cf, requirement: Option<&Cf>) -> Result<(), SignatureError> {
    let requirement = requirement.map_or(ptr::null(), |r| r.0.as_ptr().cast_const());
    // SAFETY: `code` is a live code object and `requirement` a live requirement or null.
    match unsafe { SecCodeCheckValidity(code.0.as_ptr(), 0, requirement) } {
        0 => Ok(()),
        UNSIGNED => Err(SignatureError::Unsigned),
        REQUIREMENT_FAILED => Err(SignatureError::OtherSigner),
        status => Err(invalid(status)),
    }
}

/// The path of the program the process `pid` runs, as the system names it.
fn program(pid: u32) -> Option<PathBuf> {
    let pid = libc::c_int::try_from(pid).ok()?;
    let mut buffer = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let size = u32::try_from(buffer.len()).ok()?;
    // SAFETY: `buffer` is valid for `size` bytes, and the call writes at most that many.
    let written = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), size) };
    let written = usize::try_from(written).ok().filter(|&n| n > 0)?;
    buffer.truncate(written);
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(&buffer)))
}

/// Whether `program`, as the system names a running one, is `executable`: the same path once
/// both are resolved, so that a link to it counts and another file does not.
fn same_program(program: &Path, executable: &Path) -> bool {
    match (program.canonicalize(), executable.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => program == executable,
    }
}

#[cfg(test)]
mod tests {
    use std::os::fd::AsFd as _;
    use std::path::Path;

    use super::{SignatureError, Signer, check_peer_signed_like_this_app, program, same_program};

    #[test]
    fn a_descriptor_that_is_no_socket_names_no_peer() {
        let file = std::fs::File::open("/dev/null").unwrap();
        assert_eq!(
            check_peer_signed_like_this_app(file.as_fd(), Path::new("/bin/ls"), Signer::AdHoc),
            Err(SignatureError::PeerUnknown)
        );
    }

    #[test]
    fn a_program_is_named_by_its_resolved_path() {
        let this = std::env::current_exe().unwrap();
        assert!(same_program(&program(std::process::id()).unwrap(), &this));
        assert!(!same_program(Path::new("/bin/ls"), &this));
        assert!(program(u32::MAX).is_none());
    }
}
