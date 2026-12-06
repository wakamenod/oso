//! What `W` makes of a listed file (ADR 0206, "A listed file in a page: `W`"): which names open
//! as a page, and the `file:` address of a file's real place, written so that it names that
//! place and nothing else.
//!
//! Must not depend on: `app`, the browser or the file system; these are pure functions of
//! names and paths.
//!
//! - Only a name ending in `.html`, `.htm` or `.xhtml`, ASCII case aside, opens: Chromium takes a
//!   file's type from its name and sniffs one with none, which could show any file as HTML.
//! - The address is `file://` and the absolute path, every byte but ASCII letters, digits, `-`,
//!   `.`, `_`, `~` and `/` percent-encoded, a path that is not UTF-8 byte by byte: no `#`, `?`,
//!   `%`, `\`, space or control character can make it name another file, a fragment or a
//!   query. It must decode back to the same path, within [`ADDRESS_BYTES`].

use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};

/// The longest address a file page is given, as the browser reads at most that of one.
pub(crate) const ADDRESS_BYTES: usize = 4096;

/// The endings of the names `W` opens.
const HTML: [&str; 3] = ["html", "htm", "xhtml"];

/// Whether a file named `name` opens as a page: one ending in an HTML extension.
pub(crate) fn opens_as_page(name: &OsStr) -> bool {
    let Some(ending) = Path::new(name).extension().and_then(OsStr::to_str) else {
        return false;
    };
    HTML.iter().any(|html| ending.eq_ignore_ascii_case(html))
}

/// Whether `byte` is written as itself in a file page's address.
const fn plain(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/')
}

/// The `file:` address of `path`, an absolute path, if it decodes back to `path` within
/// [`ADDRESS_BYTES`].
pub(crate) fn file_address(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let mut address = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if plain(byte) {
            address.push(char::from(byte));
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    let back = path_of(&address)?;
    (address.len() <= ADDRESS_BYTES && back == path).then_some(address)
}

/// The path a file page's `address` names, if it is one oso writes.
pub(crate) fn path_of(address: &str) -> Option<PathBuf> {
    let encoded = address.strip_prefix("file:///")?;
    let mut bytes = vec![b'/'];
    let mut at = encoded.bytes();
    while let Some(byte) = at.next() {
        match byte {
            b'%' => {
                let high = char::from(at.next()?).to_digit(16)?;
                let low = char::from(at.next()?).to_digit(16)?;
                bytes.push(u8::try_from(high * 16 + low).ok()?);
            }
            byte if plain(byte) => bytes.push(byte),
            _ => return None,
        }
    }
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests;
