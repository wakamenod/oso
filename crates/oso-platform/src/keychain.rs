//! A generic password in the person's keychain, read with the Security framework: the token a
//! dist reads its private repository of builds with (ADR 0212). The person adds the item once,
//! with `security add-generic-password`, naming oso as the program that may read it without a
//! dialog; any other program asks the person first. Its password is never written anywhere:
//! [`Secret`] shows nothing of it and overwrites it when dropped.
//!
//! Must not depend on: `clipboard`, `control`, `file_meta`, `privacy`, `process`, `text` or
//! `window`.

use std::ffi::{c_char, c_long, c_uchar, c_ulong, c_void};
use std::fmt;
use std::ptr::{self, NonNull};

type OsStatus = i32;

/// `errSecItemNotFound`.
const NOT_FOUND: OsStatus = -25300;
/// `errSecUserCanceled`: the person said no to the dialog.
const CANCELED: OsStatus = -128;
/// `errSecAuthFailed`.
const AUTH_FAILED: OsStatus = -25293;
/// `errSecInteractionNotAllowed`: a dialog was needed and could not be shown.
const NO_DIALOG: OsStatus = -25308;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;
/// The most bytes of an account read.
const MOST_ACCOUNT: usize = 256;
/// The most bytes of a password taken.
const MOST_SECRET: usize = 4096;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecClass: *const c_void;
    static kSecClassGenericPassword: *const c_void;
    static kSecAttrService: *const c_void;
    static kSecAttrAccount: *const c_void;
    static kSecMatchLimit: *const c_void;
    static kSecMatchLimitOne: *const c_void;
    static kSecReturnAttributes: *const c_void;
    static kSecReturnData: *const c_void;
    static kSecValueData: *const c_void;
    fn SecItemCopyMatching(query: *const c_void, result: *mut *const c_void) -> OsStatus;
}

// CoreFoundation, which every macOS program links.
unsafe extern "C" {
    static kCFBooleanTrue: *const c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
    fn CFRelease(object: *const c_void);
    fn CFDictionaryCreate(
        allocator: *const c_void,
        keys: *const *const c_void,
        values: *const *const c_void,
        count: c_long,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> *const c_void;
    fn CFDictionaryGetValue(dictionary: *const c_void, key: *const c_void) -> *const c_void;
    fn CFGetTypeID(object: *const c_void) -> c_ulong;
    fn CFDictionaryGetTypeID() -> c_ulong;
    fn CFStringGetTypeID() -> c_ulong;
    fn CFDataGetTypeID() -> c_ulong;
    fn CFStringCreateWithBytes(
        allocator: *const c_void,
        bytes: *const c_uchar,
        length: c_long,
        encoding: u32,
        external: u8,
    ) -> *const c_void;
    fn CFStringGetCString(
        text: *const c_void,
        buffer: *mut c_char,
        size: c_long,
        encoding: u32,
    ) -> u8;
    fn CFDataGetLength(data: *const c_void) -> c_long;
    fn CFDataGetBytePtr(data: *const c_void) -> *const c_uchar;
}

/// A password, which shows nothing of itself and is overwritten when dropped.
pub struct Secret(Vec<u8>);

impl Secret {
    /// Its bytes, for the one place that sends it.
    #[must_use]
    pub fn expose(&self) -> &[u8] {
        &self.0
    }
}

/// Bytes that hold a password, such as a request that carries it, kept as a secret.
impl From<Vec<u8>> for Secret {
    fn from(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: `byte` is a valid, aligned place in the vector this value owns; a
            // volatile write is not removed as a write to memory about to be freed would be.
            unsafe { ptr::write_volatile(byte, 0) };
        }
    }
}

/// A generic password item: its account and its password.
#[derive(Debug)]
pub struct Item {
    /// The item's account, as the person wrote it.
    pub account: String,
    /// Its password.
    pub secret: Secret,
}

/// Why an item could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeychainError {
    /// The person said no, or a dialog was needed and could not be shown.
    Refused,
    /// The item is not a generic password with an account and a password of the sizes taken.
    Malformed,
    /// The Security framework failed with this status.
    Failed(OsStatus),
}

impl fmt::Display for KeychainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Refused => f.write_str("the keychain did not let oso read it"),
            Self::Malformed => {
                f.write_str("the keychain item has no account or password oso takes")
            }
            Self::Failed(status) => write!(f, "the keychain could not be read (status {status})"),
        }
    }
}

impl std::error::Error for KeychainError {}

/// The generic password whose service is `service`, from the person's keychains: `None` when
/// there is none. The keychain may ask the person first, so it waits for them, and is never
/// called on the UI thread.
///
/// # Errors
///
/// Why it could not be read, as a [`KeychainError`].
pub fn generic_password(service: &str) -> Result<Option<Item>, KeychainError> {
    let Some(found) = find(service, true)? else {
        return Ok(None);
    };
    let account = account(&found)?;
    // SAFETY: `found` is a live dictionary; the value is borrowed from it, which outlives its
    // use here.
    let data = unsafe { CFDictionaryGetValue(found.0.as_ptr(), kSecValueData) };
    // SAFETY: the type id is the framework's.
    if !is_a(data, unsafe { CFDataGetTypeID() }) {
        return Err(KeychainError::Malformed);
    }
    // SAFETY: `data` is a live CFData; its bytes are valid for its length while it lives.
    let (bytes, length) = unsafe { (CFDataGetBytePtr(data), CFDataGetLength(data)) };
    let length = usize::try_from(length).map_err(|_| KeychainError::Malformed)?;
    if bytes.is_null() || length == 0 || length > MOST_SECRET {
        return Err(KeychainError::Malformed);
    }
    // SAFETY: `bytes` holds `length` bytes while `data`, borrowed from `found`, lives.
    let secret = Secret(unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec());
    Ok(Some(Item { account, secret }))
}

/// The account of the generic password whose service is `service`: `None` when there is none.
/// The password is not asked for, so the keychain asks the person nothing (ADR 0377). It waits
/// for the keychain, so it is never called on the UI thread.
///
/// # Errors
///
/// Why it could not be read, as a [`KeychainError`].
pub fn generic_password_account(service: &str) -> Result<Option<String>, KeychainError> {
    find(service, false)?
        .map(|found| account(&found))
        .transpose()
}

/// The attributes of the first generic password whose service is `service`, as a dictionary,
/// with its password too if `password`.
fn find(service: &str, password: bool) -> Result<Option<Cf>, KeychainError> {
    let service = cf_string(service).ok_or(KeychainError::Malformed)?;
    // SAFETY: each is a constant of the framework, valid for the life of the process.
    let (keys, values) = unsafe {
        (
            [
                kSecClass,
                kSecAttrService,
                kSecMatchLimit,
                kSecReturnAttributes,
                kSecReturnData,
            ],
            [
                kSecClassGenericPassword,
                service.0.as_ptr().cast_const(),
                kSecMatchLimitOne,
                kCFBooleanTrue,
                kCFBooleanTrue,
            ],
        )
    };
    // The last asks for the password: without it, only the attributes come.
    let count = if password { keys.len() } else { keys.len() - 1 };
    let count = c_long::try_from(count).map_err(|_| KeychainError::Malformed)?;
    // SAFETY: `keys` and `values` hold at least `count` live objects each; the callbacks are
    // the framework's for CF types, so the dictionary retains them; it is owned by `Cf`.
    let query = Cf::new(unsafe {
        CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            count,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        )
    })
    .ok_or(KeychainError::Failed(0))?;
    let mut result = ptr::null();
    // SAFETY: `query` is a live dictionary; what is written to `result` is owned by `Cf`.
    let status = unsafe { SecItemCopyMatching(query.0.as_ptr(), &raw mut result) };
    let result = Cf::new(result);
    match status {
        0 => {}
        NOT_FOUND => return Ok(None),
        CANCELED | AUTH_FAILED | NO_DIALOG => return Err(KeychainError::Refused),
        status => return Err(KeychainError::Failed(status)),
    }
    let found = result.ok_or(KeychainError::Malformed)?;
    // SAFETY: the type id is the framework's.
    if !is_a(found.0.as_ptr(), unsafe { CFDictionaryGetTypeID() }) {
        return Err(KeychainError::Malformed);
    }
    Ok(Some(found))
}

/// The account in `found`, a dictionary of [`find`]'s.
fn account(found: &Cf) -> Result<String, KeychainError> {
    // SAFETY: `found` is a live dictionary; the value is borrowed from it, which outlives its
    // use here.
    let account = unsafe { CFDictionaryGetValue(found.0.as_ptr(), kSecAttrAccount) };
    // SAFETY: the type id is the framework's.
    if !is_a(account, unsafe { CFStringGetTypeID() }) {
        return Err(KeychainError::Malformed);
    }
    string(account).ok_or(KeychainError::Malformed)
}

/// Whether `value`, null or a live object, has the type `id`.
fn is_a(value: *const c_void, id: c_ulong) -> bool {
    // SAFETY: `value`, when not null, is a live object, as this function's callers keep it.
    !value.is_null() && unsafe { CFGetTypeID(value) } == id
}

/// `text` as a CFString.
fn cf_string(text: &str) -> Option<Cf> {
    let length = c_long::try_from(text.len()).ok()?;
    // SAFETY: `text` is valid UTF-8 of `length` bytes during the call; the string is owned by
    // `Cf`.
    Cf::new(unsafe { CFStringCreateWithBytes(ptr::null(), text.as_ptr(), length, UTF8, 0) })
}

/// The CFString `text` as a `String`, if it fits [`MOST_ACCOUNT`] bytes.
fn string(text: *const c_void) -> Option<String> {
    let mut buffer = vec![0_u8; MOST_ACCOUNT];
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
    use super::{Secret, generic_password, generic_password_account};

    #[test]
    fn a_service_with_no_item_reads_as_none() {
        // A service no one uses; the search finds nothing and asks no one. A user with no
        // keychain to search, as a runner's may be, gets an error instead, never an item.
        let found = generic_password("io.github.wakamenod.oso.test-no-such-item-7f3a");
        assert!(!matches!(found, Ok(Some(_))), "{found:?}");
        let account = generic_password_account("io.github.wakamenod.oso.test-no-such-item-7f3a");
        assert!(!matches!(account, Ok(Some(_))), "{account:?}");
    }

    #[test]
    fn a_secret_shows_nothing_of_itself() {
        let secret = Secret(b"ghp_example".to_vec());
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        assert_eq!(secret.expose(), b"ghp_example");
    }
}
