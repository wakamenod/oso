//! Whether code on disk is signed as this app is, for CEF's framework before oso loads it
//! (ADR 0206): a valid signature, checked strictly with its nested code and every
//! architecture, made by the certificate that signed this process. An app signed ad hoc has no
//! certificate, so for it the signature need only be valid.
//!
//! Must not depend on: `clipboard`, `control`, `file_meta`, `privacy`, `process`, `text` or
//! `window`.

use std::ffi::{c_long, c_uchar, c_void};
use std::fmt;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::{self, NonNull};

type OsStatus = i32;

/// `kSecCSCheckAllArchitectures | kSecCSCheckNestedCode | kSecCSStrictValidate`.
const STRICT: u32 = (1 << 0) | (1 << 3) | (1 << 4);
/// `kSecCSSigningInformation`: the certificates among the signing information.
const SIGNING_INFORMATION: u32 = 1 << 1;
/// `errSecCSUnsigned`.
const UNSIGNED: OsStatus = -67062;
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
    fn SecCertificateCopyData(certificate: *const c_void) -> *const c_void;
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
}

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
    let requirement = match own_leaf_sha1().map_err(SignatureError::OwnUnreadable)? {
        Some(leaf) => Some(requirement(&leaf).map_err(SignatureError::OwnUnreadable)?),
        None => None,
    };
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
    let code = Cf::new(code).ok_or(SignatureError::Invalid(status))?;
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

/// The SHA-1 of the certificate that signed this process, or `None` if it is signed ad hoc.
fn own_leaf_sha1() -> Result<Option<[u8; 20]>, OsStatus> {
    let mut code = ptr::null();
    // SAFETY: the code object written to `code` is owned by `Cf`.
    let status = unsafe { SecCodeCopySelf(0, &raw mut code) };
    let code = Cf::new(code).ok_or(status)?;
    let mut information = ptr::null();
    // SAFETY: `code` is a live code object, which the call accepts as static code; the
    // dictionary written to `information` is owned by `Cf`.
    let status = unsafe {
        SecCodeCopySigningInformation(code.0.as_ptr(), SIGNING_INFORMATION, &raw mut information)
    };
    let information = Cf::new(information).ok_or(status)?;
    // SAFETY: `information` is a live dictionary; the key is the framework's constant. The
    // value, if any, is borrowed from the dictionary, which outlives its use here.
    let certificates =
        unsafe { CFDictionaryGetValue(information.0.as_ptr(), kSecCodeInfoCertificates) };
    // SAFETY: a non-null value under this key is a CFArray of certificates, leaf first.
    if certificates.is_null() || unsafe { CFArrayGetCount(certificates) } < 1 {
        return Ok(None);
    }
    // SAFETY: index 0 exists, as counted above; the certificate is borrowed from the array.
    let leaf = unsafe { CFArrayGetValueAtIndex(certificates, 0) };
    // SAFETY: `leaf` is a live certificate; its data is owned by `Cf`.
    let data = Cf::new(unsafe { SecCertificateCopyData(leaf) }).ok_or(status)?;
    // SAFETY: `data` is a live CFData; its bytes are valid for its length while it lives.
    let (bytes, length) = unsafe {
        (
            CFDataGetBytePtr(data.0.as_ptr()),
            CFDataGetLength(data.0.as_ptr()),
        )
    };
    let length = u32::try_from(length).map_err(|_| status)?;
    let mut digest = [0_u8; 20];
    // SAFETY: `bytes` holds `length` bytes, and `digest` the 20 that SHA-1 writes.
    unsafe { CC_SHA1(bytes.cast(), length, digest.as_mut_ptr()) };
    Ok(Some(digest))
}

/// The requirement "signed by the certificate whose SHA-1 is `leaf`".
fn requirement(leaf: &[u8; 20]) -> Result<Cf, OsStatus> {
    let text = requirement_text(leaf);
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

    use super::{SignatureError, check_signed_like_this_app, requirement, requirement_text};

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
