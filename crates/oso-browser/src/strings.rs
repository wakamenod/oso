//! CEF's strings, UTF-16 in `cef_string_t`, to and from Rust's: oso's own, which CEF only
//! reads while a call lasts, and CEF's, which oso reads and frees with the framework's own
//! function.
//!
//! Must not depend on: `runtime` or `handlers`; this only converts.

use std::path::Path;

use crate::capi::{cef_string_t, cef_string_userfree_t};
use crate::table::Table;

/// A string of oso's in CEF's form, which CEF reads and copies but never frees, as it has no
/// destructor.
pub(crate) struct CefText {
    units: Vec<u16>,
}

impl CefText {
    pub(crate) fn new(text: &str) -> Self {
        Self {
            units: text.encode_utf16().collect(),
        }
    }

    /// A path as CEF takes it, or `None` if it is not UTF-8, which CEF's paths must be.
    pub(crate) fn of_path(path: &Path) -> Option<Self> {
        path.to_str().map(Self::new)
    }

    /// A `cef_string_t` that borrows this text: valid while `self` is neither moved from,
    /// changed nor dropped.
    pub(crate) fn as_cef(&self) -> cef_string_t {
        cef_string_t {
            str_: self.units.as_ptr().cast_mut(),
            length: self.units.len(),
            dtor: None,
        }
    }
}

/// The units of a string CEF gives, empty for a null one.
///
/// # Safety
///
/// `string` is null or points at a `cef_string_t` whose `str_` holds `length` units, both
/// valid for `'a`.
pub(crate) unsafe fn units<'a>(string: *const cef_string_t) -> &'a [u16] {
    // SAFETY: the caller's promise: null or a valid string for `'a`.
    let Some(string) = (unsafe { string.as_ref() }) else {
        return &[];
    };
    if string.str_.is_null() || string.length == 0 {
        return &[];
    }
    // SAFETY: the caller's promise: `str_` holds `length` units for `'a`.
    unsafe { std::slice::from_raw_parts(string.str_.cast_const(), string.length) }
}

/// A string CEF gives, as Rust's, with any unpaired surrogate replaced.
///
/// # Safety
///
/// As for [`units`].
pub(crate) unsafe fn read(string: *const cef_string_t) -> String {
    // SAFETY: the caller's promise, passed on.
    String::from_utf16_lossy(unsafe { units(string) })
}

/// A string CEF gave to be freed by its taker: its text, and the string freed. Empty for null.
///
/// # Safety
///
/// `string` is null or a `cef_string_userfree_t` that CEF gave and nothing else frees.
pub(crate) unsafe fn take(table: &Table, string: cef_string_userfree_t) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise: a valid string of CEF's, read before it is freed.
    let text = unsafe { read(string) };
    // SAFETY: CEF gave it to be freed by this function, once.
    unsafe { (table.string_userfree_free)(string) };
    text
}

/// At most `most` UTF-16 units of a string CEF gave to be freed by its taker, and the string
/// freed: for a site's text, however long. Empty for null.
///
/// # Safety
///
/// As for [`take`].
pub(crate) unsafe fn take_cut(table: &Table, string: cef_string_userfree_t, most: usize) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: the caller's promise: a valid string of CEF's, read before it is freed.
    let all = unsafe { units(string) };
    let text = String::from_utf16_lossy(&all[..all.len().min(most)]);
    // SAFETY: CEF gave it to be freed by this function, once.
    unsafe { (table.string_userfree_free)(string) };
    text
}

#[cfg(test)]
mod tests {
    use super::{CefText, read, units};

    #[test]
    fn a_text_reads_back_as_it_was() {
        for text in ["", "https://example.com/", "日本語 🌸"] {
            let ours = CefText::new(text);
            let cef = ours.as_cef();
            // SAFETY: `cef` borrows `ours`, which is alive.
            assert_eq!(unsafe { read(&cef) }, text);
        }
    }

    #[test]
    fn a_null_string_is_empty() {
        // SAFETY: null is allowed.
        assert!(unsafe { units(std::ptr::null()) }.is_empty());
    }
}
