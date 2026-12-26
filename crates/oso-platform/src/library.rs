//! Loading a shared library by its path, and finding its symbols, for CEF's framework, which
//! oso loads only when the first page opens (ADR 0206), and for CoreSimulator, which only the
//! device helper loads (ADR 0357). A library once loaded stays loaded for
//! the life of the process: CEF cannot be unloaded, so there is no `dlclose`. Before the first
//! load, `stand_in` registers stand-ins for the system's malloc zones, as CEF's framework
//! swaps the default zone while other threads free (ADR 0206, "Loading").
//!
//! Must not depend on: `clipboard`, `control`, `file_meta`, `privacy`, `process`, `text` or
//! `window`.

use std::ffi::{CStr, CString, c_void};
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::Path;
use std::ptr::NonNull;

mod stand_in;

/// A shared library loaded into this process for good.
#[derive(Debug)]
pub struct Library {
    handle: NonNull<c_void>,
}

// SAFETY: the handle is only passed to `dlsym`, which dyld makes safe to call from any thread,
// and the library is never unloaded, so the handle stays valid wherever it is sent or shared.
unsafe impl Send for Library {}
// SAFETY: as for `Send`; `&Library` allows only `symbol`, which reads.
unsafe impl Sync for Library {}

impl Library {
    /// Loads the library at `path`, binding all its symbols now (`RTLD_NOW`) and keeping them
    /// out of the process's global namespace (`RTLD_LOCAL`). Loading runs the library's
    /// initializers and may take seconds the first time the system sees its code, so never on
    /// the UI thread. The first call registers stand-ins for the system's malloc zones first.
    ///
    /// # Errors
    ///
    /// `InvalidInput` if `path` is not absolute (a bare name would be looked for in the
    /// system's search paths) or holds a NUL byte, and an error with the loader's message if
    /// the library cannot be loaded.
    pub fn open(path: &Path) -> io::Result<Self> {
        if !path.is_absolute() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a library is loaded only by an absolute path",
            ));
        }
        let path = CString::new(path.as_os_str().as_bytes())
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "a NUL byte in the path"))?;
        stand_in::register();
        // SAFETY: `path` is a NUL-terminated string that outlives the call. Loading runs the
        // library's initializers, which is what the caller asks for.
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        NonNull::new(handle)
            .map(|handle| Self { handle })
            .ok_or_else(|| io::Error::other(last_error()))
    }

    /// The address of the symbol `name`, if the library or one it loaded defines it. What the
    /// address points to, and its type, are the caller's to know.
    #[must_use]
    pub fn symbol(&self, name: &CStr) -> Option<NonNull<c_void>> {
        // SAFETY: `self.handle` came from `dlopen` and is never closed; `name` is a
        // NUL-terminated string that outlives the call.
        NonNull::new(unsafe { libc::dlsym(self.handle.as_ptr(), name.as_ptr()) })
    }
}

/// The loader's message for the last failure on this thread.
fn last_error() -> String {
    // SAFETY: `dlerror` returns null or a NUL-terminated string that stays valid until the
    // next `dl*` call on this thread; it is copied before any.
    let message = unsafe { libc::dlerror() };
    if message.is_null() {
        return "the library could not be loaded".to_owned();
    }
    // SAFETY: as above, non-null and NUL-terminated.
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;
    use std::path::Path;

    use super::Library;

    #[test]
    fn loads_a_system_library_and_finds_its_symbols() {
        let library = Library::open(Path::new("/usr/lib/libSystem.B.dylib")).unwrap();
        assert!(library.symbol(c"getpid").is_some());
        assert!(library.symbol(c"oso_no_such_symbol").is_none());
    }

    #[test]
    fn refuses_a_relative_path_or_a_nul_byte() {
        let relative = Library::open(Path::new("libSystem.B.dylib")).unwrap_err();
        assert_eq!(relative.kind(), ErrorKind::InvalidInput);
        let nul = Library::open(Path::new("/usr/lib/a\0b.dylib")).unwrap_err();
        assert_eq!(nul.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn says_why_a_library_could_not_be_loaded() {
        let missing = Library::open(Path::new("/nonexistent/oso/libnone.dylib")).unwrap_err();
        assert!(missing.to_string().contains("libnone.dylib"), "{missing}");
    }
}
