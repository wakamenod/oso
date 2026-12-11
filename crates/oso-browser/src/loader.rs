//! Loading CEF's framework (ADR 0206, "Checks before `dlopen`"): its signature must be valid
//! and made by the certificate that signed oso; then `dlopen`; then, before anything else is
//! called, `cef_api_hash` for oso's API version must give the hash these bindings were made
//! for. A framework that does not serve oso's version answers with no hash (E3). Then
//! `cef_version_info` says which CEF and Chromium it is, for the person.
//!
//! Must not depend on: `crate`, the root, which only wires; this only loads and checks.

use std::fmt;
use std::io;
use std::path::Path;

#[cfg(all(target_os = "macos", feature = "browser"))]
use oso_platform::signature::SignatureError;

/// The CEF API version oso is built for (ADR 0206, Q7). A framework serves a range of API
/// versions, and `Framework::load` refuses one that does not serve this one.
pub const API_VERSION: i32 = 15800;

/// The name of the framework's library inside its bundle.
#[cfg(all(target_os = "macos", feature = "browser"))]
pub(crate) const LIBRARY: &str = "Chromium Embedded Framework";

/// The name of the framework's bundle in `oso.app/Contents/Frameworks`.
#[cfg(all(target_os = "macos", feature = "browser"))]
pub(crate) const FRAMEWORK: &str = "Chromium Embedded Framework.framework";

/// CEF's framework, loaded into this process for good and checked.
#[derive(Debug)]
pub struct Framework {
    #[cfg(all(target_os = "macos", feature = "browser"))]
    #[cfg_attr(
        not(target_arch = "aarch64"),
        allow(dead_code, reason = "CEF runs on Apple silicon only (ADR 0206, Q8)")
    )]
    pub(crate) library: oso_platform::library::Library,
    /// The bundle checked and loaded, the one CEF is then told to use.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    #[cfg_attr(
        not(target_arch = "aarch64"),
        allow(dead_code, reason = "CEF runs on Apple silicon only (ADR 0206, Q8)")
    )]
    pub(crate) bundle: std::path::PathBuf,
    /// The CEF and Chromium versions the library says it is, when it says.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    version: Option<(String, String)>,
}

/// Why the framework was not loaded.
#[derive(Debug)]
pub enum LoadError {
    /// Its signature is not oso's (or not valid, for an ad-hoc oso).
    #[cfg(all(target_os = "macos", feature = "browser"))]
    Signature(SignatureError),
    /// The system's loader refused it.
    Open(io::Error),
    /// It has no `cef_api_hash`, so it is no CEF framework oso can check.
    NotCef,
    /// It does not serve oso's API version: the hash it gave, if any.
    OtherApi(Option<String>),
    /// There is no browser on this system (ADR 0206, Q8: macOS only).
    Unsupported,
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(all(target_os = "macos", feature = "browser"))]
            Self::Signature(error) => write!(f, "CEF's framework is not signed as oso is: {error}"),
            Self::Open(error) => write!(f, "CEF's framework could not be loaded: {error}"),
            Self::NotCef => f.write_str("the framework has no cef_api_hash"),
            Self::OtherApi(None) => write!(
                f,
                "CEF's framework does not serve API version {}",
                API_VERSION
            ),
            Self::OtherApi(Some(hash)) => write!(
                f,
                "CEF's framework gives the hash {hash} for API version {}, not the one oso was built for",
                API_VERSION
            ),
            Self::Unsupported => f.write_str("there is no browser on this system"),
        }
    }
}

impl std::error::Error for LoadError {}

impl Framework {
    /// Checks and loads the framework bundle at `bundle` (`… .framework`). Checking hashes
    /// every file of it and loading may take seconds the first time, so never on the UI thread.
    /// A framework once loaded stays loaded, also when its API check fails.
    ///
    /// # Errors
    ///
    /// What failed, as a [`LoadError`]; [`LoadError::Unsupported`] off macOS.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub fn load(bundle: &Path) -> Result<Self, LoadError> {
        use oso_platform::library::Library;

        oso_platform::signature::check_signed_like_this_app(bundle)
            .map_err(LoadError::Signature)?;
        let library = Library::open(&bundle.join(LIBRARY)).map_err(LoadError::Open)?;
        check_api(&library)?;
        let version = read_version(&library);
        Ok(Self {
            library,
            bundle: bundle.to_owned(),
            version,
        })
    }

    /// The CEF version and the Chromium version of the library loaded, as `cef_version_info`
    /// gives them, such as `("158.0.7", "158.0.8127.108")`: the numbers alone, with no commit.
    /// `None` if it did not say.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    #[must_use]
    pub fn version(&self) -> Option<(&str, &str)> {
        let (cef, chromium) = self.version.as_ref()?;
        Some((cef, chromium))
    }

    /// Off macOS, or without the `browser` feature, no framework loads.
    #[cfg(not(all(target_os = "macos", feature = "browser")))]
    #[must_use]
    pub fn version(&self) -> Option<(&str, &str)> {
        None
    }

    /// Off macOS, or without the `browser` feature, there is no browser (ADR 0206, Q8).
    ///
    /// # Errors
    ///
    /// Always [`LoadError::Unsupported`].
    #[cfg(not(all(target_os = "macos", feature = "browser")))]
    pub fn load(_bundle: &Path) -> Result<Self, LoadError> {
        Err(LoadError::Unsupported)
    }
}

/// `const char* cef_api_hash(int version, int entry)`, from `include/cef_api_hash.h`.
#[cfg(all(target_os = "macos", feature = "browser"))]
type ApiHash = unsafe extern "C" fn(version: i32, entry: i32) -> *const std::ffi::c_char;

/// Whether `library` serves oso's API version with the hash these bindings were made for.
#[cfg(all(target_os = "macos", feature = "browser"))]
pub(crate) fn check_api(library: &oso_platform::library::Library) -> Result<(), LoadError> {
    use std::ffi::CStr;

    let symbol = library.symbol(c"cef_api_hash").ok_or(LoadError::NotCef)?;
    // SAFETY: `cef_api_hash` has this signature in every CEF that has the symbol, since API
    // versions were introduced; the address came from `dlsym` on a library loaded for good.
    let api_hash: ApiHash = unsafe { std::mem::transmute(symbol.as_ptr()) };
    // SAFETY: a plain call with two integers; entry 0 asks for the platform's hash. It also
    // fixes the framework's API version, which is why it is the first call made.
    let found = unsafe { api_hash(API_VERSION, 0) };
    if found.is_null() {
        return Err(LoadError::OtherApi(None));
    }
    // SAFETY: non-null, it points at a NUL-terminated string in the framework's constant
    // data, which stays loaded.
    let found = unsafe { CStr::from_ptr(found) };
    let expected = CStr::from_bytes_with_nul(crate::capi::CEF_API_HASH_15800).ok();
    if expected == Some(found) {
        Ok(())
    } else {
        Err(LoadError::OtherApi(Some(
            found.to_string_lossy().into_owned(),
        )))
    }
}

/// `int cef_version_info(int entry)`, from `include/cef_version_info.h`.
#[cfg(all(target_os = "macos", feature = "browser"))]
type VersionInfo = unsafe extern "C" fn(entry: i32) -> i32;

/// What `library`'s `cef_version_info` says: its CEF version and its Chromium version; `None`
/// if it has no such function or gives a number below zero.
#[cfg(all(target_os = "macos", feature = "browser"))]
fn read_version(library: &oso_platform::library::Library) -> Option<(String, String)> {
    let symbol = library.symbol(c"cef_version_info")?;
    // SAFETY: `cef_version_info` takes an int and returns an int in every CEF that has the
    // symbol; the address came from `dlsym` on a library loaded for good.
    let version_info: VersionInfo = unsafe { std::mem::transmute(symbol.as_ptr()) };
    // The entries the header lists: CEF's major, minor and patch, its commit number, then
    // Chromium's major, minor, build and patch.
    let mut numbers = [0_u32; 8];
    for (entry, number) in (0_i32..).zip(&mut numbers) {
        // SAFETY: a plain call with an entry from 0 to 7, each one the header lists; it reads
        // constants, and `cef_api_hash` already fixed the API version.
        let value = unsafe { version_info(entry) };
        *number = u32::try_from(value).ok()?;
    }
    let [major, minor, patch, _, c_major, c_minor, c_build, c_patch] = numbers;
    Some((
        format!("{major}.{minor}.{patch}"),
        format!("{c_major}.{c_minor}.{c_build}.{c_patch}"),
    ))
}

#[cfg(all(test, target_os = "macos", feature = "browser"))]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{API_VERSION, Framework, LoadError};

    #[test]
    fn the_bindings_were_generated_for_the_pinned_api_version() {
        assert_eq!(crate::capi::GENERATED_FOR, API_VERSION);
        assert_eq!(
            i32::try_from(crate::capi::CEF_API_VERSION_15800).ok(),
            Some(API_VERSION)
        );
    }

    #[test]
    fn a_missing_framework_is_refused_by_its_signature() {
        let missing = Framework::load(Path::new("/nonexistent/oso/None.framework"));
        assert!(
            matches!(missing, Err(LoadError::Signature(_))),
            "{missing:?}"
        );
    }

    #[test]
    fn a_signed_bundle_with_no_cef_library_is_not_loaded() {
        // A system app is validly signed, so an ad-hoc test binary passes the signature
        // check; it has no library by CEF's name.
        let found = Framework::load(Path::new("/System/Applications/Calculator.app"));
        assert!(matches!(found, Err(LoadError::Open(_))), "{found:?}");
    }

    /// Needs a CEF framework signed ad hoc at `OSO_CEF_FRAMEWORK`: `just` never has one, so it
    /// runs by hand. With `OSO_CEF_EXPECT=other`, the framework must refuse oso's version.
    #[test]
    #[ignore = "needs a CEF framework at OSO_CEF_FRAMEWORK"]
    fn loads_a_real_framework() {
        let bundle = PathBuf::from(std::env::var_os("OSO_CEF_FRAMEWORK").unwrap());
        let loaded = Framework::load(&bundle);
        if std::env::var("OSO_CEF_EXPECT").as_deref() == Ok("other") {
            assert!(matches!(loaded, Err(LoadError::OtherApi(_))), "{loaded:?}");
        } else {
            let loaded = loaded.unwrap();
            let (cef, chromium) = loaded.version().unwrap();
            assert_eq!(cef.split('.').count(), 3, "{cef}");
            assert_eq!(chromium.split('.').count(), 4, "{chromium}");
        }
    }
}
