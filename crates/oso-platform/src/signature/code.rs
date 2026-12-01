//! Who signed this process, and what code on disk is signed with, for installing a CEF build
//! into a copy of `oso.app` (ADR 0206, step B7b): the copy is signed again with the identity
//! that signed the running install, named by its certificate's SHA-1, or ad hoc; and each
//! Mach-O signed must have the hardened runtime and exactly the entitlements of ADR 0206's
//! table. The kind of identity follows `packaging/macos/browser-bundle.sh`'s rule: a leaf
//! certificate whose common name starts with `Developer ID Application:` is a Developer ID,
//! any other a local certificate. The name itself is never returned or logged.
//!
//! Must not depend on: anything but its parent's bindings.

use std::ffi::{c_char, c_long, c_void};
use std::fmt;
use std::path::Path;
use std::ptr;

use super::{
    CC_SHA1, CFArrayGetCount, CFArrayGetValueAtIndex, CFBooleanGetTypeID, CFBooleanGetValue,
    CFDataGetBytePtr, CFDataGetLength, CFDictionaryGetCount, CFDictionaryGetKeysAndValues,
    CFDictionaryGetValue, CFGetTypeID, CFNumberGetValue, CFStringGetCString, CFStringGetTypeID, Cf,
    OsStatus, SIGNING_INFORMATION, SecCertificateCopyCommonName, SecCertificateCopyData,
    SecCodeCopySelf, SecCodeCopySigningInformation, SignatureError, UTF8, kSecCodeInfoCertificates,
    kSecCodeInfoEntitlements, kSecCodeInfoEntitlementsDict, kSecCodeInfoFlags,
    kSecCodeInfoTeamIdentifier, static_code,
};

/// `kSecCSRequirementInformation`: the entitlements among the signing information.
const REQUIREMENT_INFORMATION: u32 = 1 << 2;
/// `kSecCodeSignatureRuntime`, among the code's flags.
const RUNTIME: u64 = 0x1_0000;
/// `kCFNumberSInt64Type`.
const SINT64: c_long = 4;
/// The start of a Developer ID's common name.
const DEVELOPER_ID: &str = "Developer ID Application:";
/// The most bytes of a common name or an entitlement's key read.
const NAME_BYTES: usize = 512;
/// The most entitlements read.
const MOST_ENTITLEMENTS: usize = 64;

/// Who signed this process.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Signer {
    /// Signed ad hoc, with no certificate.
    AdHoc,
    /// Signed with a certificate, named by the SHA-1 of its leaf.
    Certificate {
        /// The leaf certificate's SHA-1, which names it to `codesign --sign`.
        sha1: [u8; 20],
        /// Its common name starts with `Developer ID Application:`.
        developer_id: bool,
    },
}

impl Signer {
    /// What `codesign --sign` takes for it: `-` for ad hoc, else the SHA-1 in hex.
    #[must_use]
    pub fn identity(&self) -> String {
        match self {
            Self::AdHoc => "-".to_owned(),
            Self::Certificate { sha1, .. } => sha1.iter().map(|b| format!("{b:02X}")).collect(),
        }
    }
}

/// Only the kind: the SHA-1 is not secret, but nothing needs it in a log.
impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AdHoc => f.write_str("AdHoc"),
            Self::Certificate {
                developer_id: true, ..
            } => f.write_str("DeveloperId"),
            Self::Certificate { .. } => f.write_str("LocalCertificate"),
        }
    }
}

/// This process's leaf certificate, as [`own_leaf`] reads it.
pub(super) struct Leaf {
    pub(super) sha1: [u8; 20],
    pub(super) developer_id: bool,
}

/// Who signed this process.
///
/// # Errors
///
/// If its signature cannot be read, as [`SignatureError::OwnUnreadable`].
pub fn own_signer() -> Result<Signer, SignatureError> {
    Ok(match own_leaf().map_err(SignatureError::OwnUnreadable)? {
        None => Signer::AdHoc,
        Some(leaf) => Signer::Certificate {
            sha1: leaf.sha1,
            developer_id: leaf.developer_id,
        },
    })
}

/// The team this process was signed for, as Apple put it in its certificate (`TeamIdentifier`
/// in `codesign -dv`): `None` when it has none, as when signed ad hoc or with a certificate of
/// the person's own. A dist checks a newer dist against it (ADR 0212), so that no Team ID is
/// written anywhere in oso.
///
/// # Errors
///
/// If its signature cannot be read, as [`SignatureError::OwnUnreadable`].
pub fn own_team() -> Result<Option<String>, SignatureError> {
    let mut code = ptr::null();
    // SAFETY: the code object written to `code` is owned by `Cf`.
    let status = unsafe { SecCodeCopySelf(0, &raw mut code) };
    let code = Cf::new(code).ok_or(SignatureError::OwnUnreadable(status))?;
    let mut information = ptr::null();
    // SAFETY: `code` is a live code object, which the call accepts as static code; the
    // dictionary written to `information` is owned by `Cf`.
    let status = unsafe {
        SecCodeCopySigningInformation(code.0.as_ptr(), SIGNING_INFORMATION, &raw mut information)
    };
    let information = Cf::new(information).ok_or(SignatureError::OwnUnreadable(status))?;
    // SAFETY: `information` is a live dictionary; the key is the framework's constant. The
    // value, if any, is borrowed from the dictionary, which outlives its use here.
    let team = unsafe { CFDictionaryGetValue(information.0.as_ptr(), kSecCodeInfoTeamIdentifier) };
    // SAFETY: `team`, when not null, is a live object borrowed from the dictionary.
    if team.is_null() || unsafe { CFGetTypeID(team) != CFStringGetTypeID() } {
        return Ok(None);
    }
    Ok(string(team).filter(|team| {
        !team.is_empty() && team.len() <= 32 && team.bytes().all(|b| b.is_ascii_alphanumeric())
    }))
}

/// The certificate that signed this process, or `None` if it is signed ad hoc.
pub(super) fn own_leaf() -> Result<Option<Leaf>, OsStatus> {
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
    let mut sha1 = [0_u8; 20];
    // SAFETY: `bytes` holds `length` bytes, and `sha1` the 20 that SHA-1 writes.
    unsafe { CC_SHA1(bytes.cast(), length, sha1.as_mut_ptr()) };
    let mut name = ptr::null();
    // SAFETY: `leaf` is a live certificate; the string written to `name` is owned by `Cf`.
    let status = unsafe { SecCertificateCopyCommonName(leaf, &raw mut name) };
    let developer_id = match Cf::new(name) {
        Some(name) => string(name.0.as_ptr()).is_some_and(|n| n.starts_with(DEVELOPER_ID)),
        None if status == 0 => false,
        None => return Err(status),
    };
    Ok(Some(Leaf { sha1, developer_id }))
}

/// Checks that the code at `path` (a bundle, a framework or a single Mach-O) is signed with
/// the hardened runtime and exactly the entitlements `expected`, each `true`. It does not check
/// that the signature is valid: [`super::check_signed_like_this_app`] does. It reads the code's
/// signature, not its whole content, but still the disk, so never on the UI thread.
///
/// # Errors
///
/// What is wrong, as a [`SignatureError`]: entitlements in another form than a dictionary of
/// `true`s are refused rather than read as none.
pub fn check_entitlements(path: &Path, expected: &[&str]) -> Result<(), SignatureError> {
    let code = static_code(path)?;
    let mut information = ptr::null();
    // SAFETY: `code` is a live static code object; the dictionary is owned by `Cf`.
    let status = unsafe {
        SecCodeCopySigningInformation(
            code.0.as_ptr(),
            REQUIREMENT_INFORMATION,
            &raw mut information,
        )
    };
    let information = Cf::new(information).ok_or(SignatureError::Invalid(status))?;
    let get = |key| {
        // SAFETY: `information` is a live dictionary and `key` one of the framework's
        // constants; the value is borrowed from the dictionary, which outlives its use.
        unsafe { CFDictionaryGetValue(information.0.as_ptr(), key) }
    };
    // SAFETY: the keys are the framework's constants, read once each.
    let (flags, blob, dict) = unsafe {
        (
            get(kSecCodeInfoFlags),
            get(kSecCodeInfoEntitlements),
            get(kSecCodeInfoEntitlementsDict),
        )
    };
    let mut bits: i64 = 0;
    // SAFETY: a non-null value under this key is a CFNumber; `bits` holds the SInt64 asked.
    if flags.is_null() || unsafe { CFNumberGetValue(flags, SINT64, (&raw mut bits).cast()) } == 0 {
        return Err(SignatureError::Invalid(0));
    }
    if u64::try_from(bits).unwrap_or(0) & RUNTIME == 0 {
        return Err(SignatureError::NoHardenedRuntime);
    }
    let found = if dict.is_null() {
        if !blob.is_null() {
            return Err(SignatureError::Entitlements(
                "they are not a dictionary".to_owned(),
            ));
        }
        Vec::new()
    } else {
        true_keys(dict)?
    };
    let mut expected: Vec<&str> = expected.to_vec();
    expected.sort_unstable();
    let mut sorted: Vec<&str> = found.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    if sorted == expected {
        Ok(())
    } else {
        Err(SignatureError::Entitlements(format!(
            "found {}, wanted {}",
            listed(&sorted),
            listed(&expected)
        )))
    }
}

/// `keys` for a message, or `none`.
fn listed(keys: &[&str]) -> String {
    if keys.is_empty() {
        "none".to_owned()
    } else {
        keys.join(", ")
    }
}

/// The keys of the entitlements dictionary `dict`, refusing any value but `true` and any key but
/// a string.
fn true_keys(dict: *const c_void) -> Result<Vec<String>, SignatureError> {
    // SAFETY: `dict` is a live CFDictionary borrowed from the signing information.
    let count = unsafe { CFDictionaryGetCount(dict) };
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    if count > MOST_ENTITLEMENTS {
        return Err(SignatureError::Entitlements(format!("{count} of them")));
    }
    let mut keys = vec![ptr::null(); count];
    let mut values = vec![ptr::null(); count];
    // SAFETY: both arrays hold `count` pointers, the dictionary's size, which the call fills
    // with values borrowed from the dictionary.
    unsafe { CFDictionaryGetKeysAndValues(dict, keys.as_mut_ptr(), values.as_mut_ptr()) };
    let mut found = Vec::with_capacity(count);
    for (key, value) in keys.into_iter().zip(values) {
        // SAFETY: `key` is a live CF object borrowed from the dictionary.
        if unsafe { CFGetTypeID(key) != CFStringGetTypeID() } {
            return Err(SignatureError::Entitlements(
                "a key is no string".to_owned(),
            ));
        }
        let key = string(key)
            .ok_or_else(|| SignatureError::Entitlements("a key cannot be read".to_owned()))?;
        // SAFETY: `value` is a live CF object borrowed from the dictionary; it is read as a
        // boolean only once its type says it is one.
        let is_true =
            unsafe { CFGetTypeID(value) == CFBooleanGetTypeID() && CFBooleanGetValue(value) != 0 };
        if !is_true {
            return Err(SignatureError::Entitlements(format!("{key} is not true")));
        }
        found.push(key);
    }
    Ok(found)
}

/// The CFString `text` as Rust's, if it fits [`NAME_BYTES`].
fn string(text: *const c_void) -> Option<String> {
    let mut buffer = vec![0_u8; NAME_BYTES];
    let size = c_long::try_from(buffer.len()).ok()?;
    // SAFETY: `text` is a live CFString; `buffer` holds `size` bytes, which the call writes
    // with a NUL at the end, or fails.
    let read =
        unsafe { CFStringGetCString(text, buffer.as_mut_ptr().cast::<c_char>(), size, UTF8) };
    if read == 0 {
        return None;
    }
    let end = buffer.iter().position(|&b| b == 0)?;
    buffer.truncate(end);
    String::from_utf8(buffer).ok()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Signer, check_entitlements, own_signer};
    use crate::signature::SignatureError;

    #[test]
    fn a_test_binary_is_signed_ad_hoc() {
        // `cargo test` binaries are signed ad hoc by the linker.
        let signer = own_signer().unwrap();
        assert_eq!(signer, Signer::AdHoc);
        assert_eq!(signer.identity(), "-");
    }

    #[test]
    fn a_certificate_is_named_by_its_sha1_and_debug_shows_only_the_kind() {
        let signer = Signer::Certificate {
            sha1: [0xab; 20],
            developer_id: true,
        };
        assert_eq!(signer.identity(), "AB".repeat(20));
        assert_eq!(format!("{signer:?}"), "DeveloperId");
    }

    #[test]
    fn code_without_the_hardened_runtime_is_refused_and_a_missing_file_too() {
        // The linker's ad-hoc signature has no runtime flag.
        let own = std::env::current_exe().unwrap();
        assert_eq!(
            check_entitlements(&own, &[]),
            Err(SignatureError::NoHardenedRuntime)
        );
        assert!(matches!(
            check_entitlements(Path::new("/nonexistent/oso/None.framework"), &[]),
            Err(SignatureError::Invalid(_))
        ));
    }
}
