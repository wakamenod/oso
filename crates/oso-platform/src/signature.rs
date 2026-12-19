//! Whether code on disk is signed as this app is, for CEF's framework before oso loads it
//! (ADR 0206): a valid signature, checked strictly with its nested code and every
//! architecture, made by the certificate that signed this process. An app signed ad hoc has no
//! certificate, so for it the signature need only be valid. Also a file's SHA-256, for a
//! download the browser's updater checks against its list before unpacking it; and, for
//! installing a CEF build into a copy of `oso.app` (step B7b), who signed this process and
//! whether code has the hardened runtime and exactly the entitlements asked for. And, for the
//! browser's extensions (step B5), a SHA-256 fed a part at a time and whether a public key
//! signed a digest, as a CRX's proofs are checked. And whether the process at the other end of a
//! socket runs code so signed, judged on the running process (`peer`), for a session's host and
//! oso (ADR 0312). In every macOS build.
//!
//! Must not depend on: `clipboard`, `control`, `file_meta`, `privacy`, `process`, `text` or
//! `window`.

use std::ffi::{c_char, c_long, c_uchar, c_ulong, c_void};
use std::fmt;
use std::fs::File;
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{self, NonNull};

mod code;
mod der;
mod keys;
mod peer;

pub use code::{Signer, check_entitlements, own_signer, own_team};
pub use keys::{KeyKind, verify_digest};
pub use peer::check_peer_signed_like_this_app;

type OsStatus = i32;

/// `kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate`.
const STRICT: u32 = (1 << 0) | (1 << 3) | (1 << 4);
/// `kSecCSSigningInformation`: the certificates among the signing information.
const SIGNING_INFORMATION: u32 = 1 << 1;
/// `errSecCSUnsigned`.
const UNSIGNED: OsStatus = -67062;
/// `errSecCSStaticCodeChanged`: a running process's file holds other code than it runs.
const STATIC_CODE_CHANGED: OsStatus = -67034;
/// `errSecErrnoBase` and `ENOENT`: a running process's file is gone.
const FILE_GONE: OsStatus = 100_002;
/// `errSecCSReqFailed`: valid, but not what the requirement asks.
const REQUIREMENT_FAILED: OsStatus = -67050;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecCodeInfoCertificates: *const c_void;
    fn SecCodeCopySelf(flags: u32, code: *mut *const c_void) -> OsStatus;
    fn SecCodeCopySigningInformation(
        code: *const c_void,
        flags: u32,
        information: *mut *const c_void,
    ) -> OsStatus;
    static kSecCodeInfoEntitlements: *const c_void;
    static kSecCodeInfoEntitlementsDict: *const c_void;
    static kSecCodeInfoFlags: *const c_void;
    static kSecCodeInfoTeamIdentifier: *const c_void;
    fn SecCertificateCopyData(certificate: *const c_void) -> *const c_void;
    fn SecCertificateCopyCommonName(
        certificate: *const c_void,
        name: *mut *const c_void,
    ) -> OsStatus;
    fn SecRequirementCreateWithString(
        text: *const c_void,
        flags: u32,
        requirement: *mut *const c_void,
    ) -> OsStatus;
    fn SecStaticCodeCreateWithPath(
        path: *const c_void,
        flags: u32,
        code: *mut *const c_void,
    ) -> OsStatus;
    fn SecStaticCodeCheckValidity(
        code: *const c_void,
        flags: u32,
        requirement: *const c_void,
    ) -> OsStatus;
}

// CoreFoundation, which every macOS program links, and CommonCrypto, in libSystem.
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFDictionaryGetCount(dictionary: *const c_void) -> c_long;
    fn CFDictionaryGetKeysAndValues(
        dictionary: *const c_void,
        keys: *mut *const c_void,
        values: *mut *const c_void,
    );
    fn CFGetTypeID(object: *const c_void) -> c_ulong;
    fn CFBooleanGetTypeID() -> c_ulong;
    fn CFBooleanGetValue(boolean: *const c_void) -> u8;
    fn CFStringGetTypeID() -> c_ulong;
    fn CFStringGetCString(
        string: *const c_void,
        buffer: *mut c_char,
        size: c_long,
        encoding: u32,
    ) -> u8;
    fn CFNumberGetValue(number: *const c_void, kind: c_long, value: *mut c_void) -> u8;
    fn CFArrayGetCount(array: *const c_void) -> c_long;
    fn CFArrayGetValueAtIndex(array: *const c_void, index: c_long) -> *const c_void;
    fn CFDataGetLength(data: *const c_void) -> c_long;
    fn CFDataGetBytePtr(data: *const c_void) -> *const c_uchar;
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const c_uchar,
        length: c_long,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        buffer: *const c_uchar,
        length: c_long,
        directory: u8,
    ) -> *const c_void;
    fn CC_SHA1(data: *const c_void, length: u32, digest: *mut c_uchar) -> *mut c_uchar;
    fn CC_SHA256_Init(context: *mut Sha256Context) -> i32;
    fn CC_SHA256_Update(context: *mut Sha256Context, data: *const c_void, length: u32) -> i32;
    fn CC_SHA256_Final(digest: *mut c_uchar, context: *mut Sha256Context) -> i32;
}

/// CommonCrypto's `CC_SHA256_CTX`: its fields are `CC_LONG`, 32 bits.
#[repr(C)]
struct Sha256Context {
    count: [u32; 2],
    hash: [u32; 8],
    wbuf: [u32; 16],
}

/// How much of a file [`file_sha256`] reads at once.
const SHA256_CHUNK: usize = 1 << 20;

/// Why code is not signed as this app is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignatureError {
    /// This process's own signature could not be read (the Security framework's status).
    OwnUnreadable(i32),
    /// The code is not signed.
    Unsigned,
    /// The code is validly signed, but not by the certificate that signed this app.
    OtherSigner,
    /// The code's signature is not valid, or the code could not be read (the status).
    Invalid(i32),
    /// The code is signed without the hardened runtime.
    NoHardenedRuntime,
    /// The code's entitlements are not the ones asked for, or cannot be read as a dictionary
    /// of `true`s.
    Entitlements(String),
    /// The system names no process at the other end of a socket, or no code it runs.
    PeerUnknown,
    /// The process at the other end of a socket runs another program than the one named.
    OtherProgram,
    /// The file the process at the other end of a socket started from was replaced or removed
    /// since, so the system cannot check the code it runs: it may be anyone's.
    ProgramReplaced,
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OwnUnreadable(status) => {
                write!(
                    f,
                    "this app's own signature could not be read (status {status})"
                )
            }
            Self::Unsigned => f.write_str("it is not signed"),
            Self::OtherSigner => f.write_str("it is signed by another certificate than this app"),
            Self::Invalid(status) => write!(f, "its signature is not valid (status {status})"),
            Self::NoHardenedRuntime => f.write_str("it is signed without the hardened runtime"),
            Self::Entitlements(why) => write!(f, "its entitlements are wrong: {why}"),
            Self::PeerUnknown => f.write_str("the process at the other end is not known"),
            Self::OtherProgram => f.write_str("the process at the other end runs another program"),
            Self::ProgramReplaced => f.write_str(
                "the program of the process at the other end was replaced or removed since it started",
            ),
        }
    }
}

impl std::error::Error for SignatureError {}

/// Checks that the code at `path` (a bundle, a framework or a single file) is validly signed,
/// with its nested code and every architecture, by the certificate that signed this process;
/// or only validly signed, if this process is signed ad hoc. It reads and hashes every file of
/// the code, which for a framework is hundreds of megabytes, so never on the UI thread.
///
/// # Errors
///
/// What is wrong, as a [`SignatureError`].
pub fn check_signed_like_this_app(path: &Path) -> Result<(), SignatureError> {
    let requirement = match code::own_leaf().map_err(SignatureError::OwnUnreadable)? {
        Some(leaf) => Some(requirement(&leaf.sha1).map_err(SignatureError::OwnUnreadable)?),
        None => None,
    };
    let code = static_code(path)?;
    let requirement = requirement
        .as_ref()
        .map_or(ptr::null(), |r| r.0.as_ptr().cast_const());
    // SAFETY: `code` is a live static code object and `requirement` a live requirement or null.
    match unsafe { SecStaticCodeCheckValidity(code.0.as_ptr(), STRICT, requirement) } {
        0 => Ok(()),
        UNSIGNED => Err(SignatureError::Unsigned),
        REQUIREMENT_FAILED => Err(SignatureError::OtherSigner),
        status => Err(SignatureError::Invalid(status)),
    }
}

/// The static code object of the code at `path`.
fn static_code(path: &Path) -> Result<Cf, SignatureError> {
    let bytes = path.as_os_str().as_bytes();
    let length = c_long::try_from(bytes.len()).map_err(|_| SignatureError::Invalid(0))?;
    // SAFETY: `bytes` is valid for `length` bytes during the call; the URL is owned by `Cf`.
    let url = Cf::new(unsafe {
        CFURLCreateFromFileSystemRepresentation(ptr::null(), bytes.as_ptr(), length, 0)
    })
    .ok_or(SignatureError::Invalid(0))?;
    let mut code = ptr::null();
    // SAFETY: `url` is a live CFURL; the code object written to `code` is owned by `Cf`.
    let status = unsafe { SecStaticCodeCreateWithPath(url.0.as_ptr(), 0, &raw mut code) };
    Cf::new(code).ok_or(SignatureError::Invalid(status))
}

/// The SHA-256 of the file at `path`, read whole. A download of hundreds of megabytes takes
/// a second or so, so never on the UI thread.
///
/// # Errors
///
/// If the file cannot be opened or read.
pub fn file_sha256(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0_u8; SHA256_CHUNK];
    loop {
        let read = match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&chunk[..read]);
    }
    Ok(hasher.finish())
}

/// A SHA-256 fed a part at a time, as a CRX's signed message is read from its file (ADR 0206,
/// B5).
pub struct Sha256 {
    context: Sha256Context,
}

impl Sha256 {
    /// A hash of nothing yet.
    #[must_use]
    pub fn new() -> Self {
        let mut context = Sha256Context {
            count: [0; 2],
            hash: [0; 8],
            wbuf: [0; 16],
        };
        // SAFETY: `context` is a live `CC_SHA256_CTX` that the call initializes.
        unsafe { CC_SHA256_Init(&raw mut context) };
        Self { context }
    }

    /// Adds `bytes` to what is hashed.
    pub fn update(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(SHA256_CHUNK) {
            // A part is at most `SHA256_CHUNK` bytes, so its length fits.
            let length = u32::try_from(part.len()).unwrap_or(u32::MAX);
            // SAFETY: the context was initialized by `new`, and `part` holds `length` bytes.
            unsafe { CC_SHA256_Update(&raw mut self.context, part.as_ptr().cast(), length) };
        }
    }

    /// The hash of all that was added.
    #[must_use]
    pub fn finish(mut self) -> [u8; 32] {
        let mut digest = [0_u8; 32];
        // SAFETY: `digest` holds the 32 bytes SHA-256 writes, and the context was initialized.
        unsafe { CC_SHA256_Final(digest.as_mut_ptr(), &raw mut self.context) };
        digest
    }
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

/// Checks that the code at `path` is validly signed, strictly and with its nested code, by a
/// certificate Apple issued to the team `team`, as the program `identifier`: another vendor's
/// program oso names, as 1Password's browser helper in a native messaging manifest (ADR 0206,
/// B5b). Both are letters, digits, `.` and `-` only, so that they read as nothing else in the
/// requirement.
///
/// # Errors
///
/// What is wrong, as a [`SignatureError`]: [`SignatureError::OtherSigner`] for code validly
/// signed by someone else or as another program.
pub fn check_signed_by_team(
    path: &Path,
    team: &str,
    identifier: &str,
) -> Result<(), SignatureError> {
    if !plain(team) || !plain(identifier) {
        return Err(SignatureError::OtherSigner);
    }
    let text = format!(
        "anchor apple generic and certificate leaf[subject.OU] = \"{team}\" and identifier \"{identifier}\""
    );
    check_requirement(path, &text)
}

/// As [`check_signed_by_team`], and also notarized by Apple: its ticket stapled, or Apple's
/// service asked. A dist checks a newer dist so before it asks to install it (ADR 0212).
///
/// # Errors
///
/// What is wrong, as a [`SignatureError`]: [`SignatureError::OtherSigner`] also for code that
/// is not notarized.
pub fn check_notarized_by_team(
    path: &Path,
    team: &str,
    identifier: &str,
) -> Result<(), SignatureError> {
    if !plain(team) || !plain(identifier) {
        return Err(SignatureError::OtherSigner);
    }
    let text = format!(
        "anchor apple generic and certificate leaf[subject.OU] = \"{team}\" and identifier \"{identifier}\" and notarized"
    );
    check_requirement(path, &text)
}

/// Whether `text` is letters, digits, `.` and `-` only, so that it reads as nothing else in a
/// requirement.
fn plain(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

/// Checks the code at `path` strictly, with its nested code, against the requirement `text`.
fn check_requirement(path: &Path, text: &str) -> Result<(), SignatureError> {
    let requirement = requirement_of(text).map_err(SignatureError::Invalid)?;
    let code = static_code(path)?;
    // SAFETY: `code` is a live static code object and `requirement` a live requirement.
    match unsafe { SecStaticCodeCheckValidity(code.0.as_ptr(), STRICT, requirement.0.as_ptr()) } {
        0 => Ok(()),
        UNSIGNED => Err(SignatureError::Unsigned),
        REQUIREMENT_FAILED => Err(SignatureError::OtherSigner),
        status => Err(SignatureError::Invalid(status)),
    }
}

/// The requirement "signed by the certificate whose SHA-1 is `leaf`".
fn requirement(leaf: &[u8; 20]) -> Result<Cf, OsStatus> {
    requirement_of(&requirement_text(leaf))
}

/// The requirement `text` says.
fn requirement_of(text: &str) -> Result<Cf, OsStatus> {
    let length = c_long::try_from(text.len()).map_err(|_| 0)?;
    // SAFETY: `text` is valid UTF-8 of `length` bytes during the call; the string is owned by `Cf`.
    let string =
        Cf::new(unsafe { CFStringCreateWithBytes(ptr::null(), text.as_ptr(), length, UTF8, 0) })
            .ok_or(0)?;
    let mut requirement = ptr::null();
    // SAFETY: `string` is a live CFString; the requirement is owned by `Cf`.
    let status =
        unsafe { SecRequirementCreateWithString(string.0.as_ptr(), 0, &raw mut requirement) };
    Cf::new(requirement).ok_or(status)
}

fn requirement_text(leaf: &[u8; 20]) -> String {
    let hex: String = leaf.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("certificate leaf = H\"{hex}\"")
}

/// A CoreFoundation object this module owns, released when dropped.
struct Cf(NonNull<c_void>);

impl Cf {
    fn new(object: *const c_void) -> Option<Self> {
        NonNull::new(object.cast_mut()).map(Self)
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        // SAFETY: the object came from a create or copy call, which hands over one reference,
        // and only this `Drop` releases it, once.
        unsafe { CFRelease(self.0.as_ptr()) };
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{
        SignatureError, check_signed_like_this_app, file_sha256, requirement, requirement_text,
    };

    #[test]
    fn a_files_sha256_is_the_standard_one_across_chunks() {
        let dir = std::env::temp_dir().join(format!("ososha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let empty = dir.join("empty");
        std::fs::write(&empty, b"").unwrap();
        // FIPS 180-2's "one million a", in one read; then a file over two reads' worth.
        let million = dir.join("million");
        std::fs::write(&million, vec![b'a'; 1_000_000]).unwrap();
        let hex = |digest: [u8; 32]| -> String {
            digest.iter().map(|byte| format!("{byte:02x}")).collect()
        };
        let empty_hash = hex(file_sha256(&empty).unwrap());
        let million_hash = hex(file_sha256(&million).unwrap());
        let big = dir.join("big");
        std::fs::write(&big, vec![b'a'; (1 << 20) * 2 + 3]).unwrap();
        let big_hash = file_sha256(&big);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(
            empty_hash,
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            million_hash,
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
        assert_eq!(
            hex(big_hash.unwrap()),
            "94444f79251aaf2956ac6d46ef04f4e1cb8aa188d97f21fecd00e068e2b235b2"
        );
        assert!(file_sha256(std::path::Path::new("/nonexistent/oso/file")).is_err());
    }

    #[test]
    fn a_requirement_names_the_leaf_by_its_hash() {
        let leaf = [0xab; 20];
        let text = requirement_text(&leaf);
        assert_eq!(text, format!("certificate leaf = H\"{}\"", "ab".repeat(20)));
        assert!(
            requirement(&leaf).is_ok(),
            "the Security framework reads {text}"
        );
    }

    #[test]
    fn a_system_binary_is_signed_as_an_ad_hoc_test_binary_needs() {
        // `cargo test` binaries are signed ad hoc by the linker, so only validity is asked.
        assert_eq!(check_signed_like_this_app(Path::new("/bin/ls")), Ok(()));
    }

    #[test]
    fn a_test_binary_has_no_team_and_ls_is_not_notarized_for_one() {
        use super::{check_notarized_by_team, own_team, requirement_of};
        // `cargo test` binaries are signed ad hoc, with no certificate and so no team.
        assert_eq!(own_team(), Ok(None));
        assert!(
            requirement_of(
                "anchor apple generic and certificate leaf[subject.OU] = \"ABCDE12345\" and identifier \"io.github.wakamenod.oso\" and notarized"
            )
            .is_ok(),
            "the Security framework reads the notarized requirement"
        );
        assert_eq!(
            check_notarized_by_team(
                Path::new("/bin/ls"),
                "ABCDE12345",
                "io.github.wakamenod.oso"
            ),
            Err(SignatureError::OtherSigner)
        );
        assert_eq!(
            check_notarized_by_team(Path::new("/bin/ls"), "AB\" or", "io.github.wakamenod.oso"),
            Err(SignatureError::OtherSigner)
        );
    }

    #[test]
    fn a_program_of_another_team_or_name_is_refused() {
        use super::check_signed_by_team;
        // `ls` is Apple's own, with no team.
        assert_eq!(
            check_signed_by_team(Path::new("/bin/ls"), "2BUA8C4S2C", "com.apple.ls"),
            Err(SignatureError::OtherSigner)
        );
        // Text that would read as more of the requirement is refused before it is asked.
        assert_eq!(
            check_signed_by_team(Path::new("/bin/ls"), "X\" or anchor apple", "a"),
            Err(SignatureError::OtherSigner)
        );
        assert!(check_signed_by_team(Path::new("/nonexistent/oso/x"), "T", "a").is_err());
    }

    #[test]
    #[ignore = "needs 1Password in /Applications"]
    fn one_passwords_browser_helper_is_its_teams() {
        let helper = "/Applications/1Password.app/Contents/Library/LoginItems/1Password Browser Helper.app/Contents/MacOS/1Password-BrowserSupport";
        let check = super::check_signed_by_team;
        assert_eq!(
            check(
                Path::new(helper),
                "2BUA8C4S2C",
                "com.1password.browser-support"
            ),
            Ok(())
        );
        assert_eq!(
            check(Path::new(helper), "2BUA8C4S2C", "com.1password.other"),
            Err(SignatureError::OtherSigner)
        );
    }

    #[test]
    fn an_unsigned_file_and_a_missing_one_are_refused() {
        let path = std::env::temp_dir().join(format!("ososig-{}", std::process::id()));
        std::fs::write(&path, b"#!/bin/sh\n").unwrap();
        let unsigned = check_signed_like_this_app(&path);
        std::fs::remove_file(&path).unwrap();
        assert_eq!(unsigned, Err(SignatureError::Unsigned));
        let missing = check_signed_like_this_app(Path::new("/nonexistent/oso/None.framework"));
        assert!(
            matches!(missing, Err(SignatureError::Invalid(_))),
            "{missing:?}"
        );
    }
}
