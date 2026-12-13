//! The person's own extensions (ADR 0311): each named by `config.toml` with an ID and the path
//! of a CRX3 package the person packed with their own key. Its package is trusted only by its
//! developer proof, whose key must give that ID, with no store proof
//! ([`crx::Publishers::Own`]), and only from a regular file at the end of a path no other user
//! can change. oso reads no private key, keeps no copy and fetches none.
//!
//! Must not depend on: `store`, `check` or `answer`; the package stays where the person put it.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};

use oso_platform::privacy::{Writers, who_can_change};

use super::{EXTENSIONS, crx};

/// The most bytes of an own extension's package read, as for a fetched one.
const MOST_PACKAGE: u64 = 96 << 20;
/// The most bytes of an own extension's name.
const MOST_NAME: usize = 32;
/// The most bytes of a package's path.
const MOST_PATH: usize = 1024;

/// An extension of the person's own, as `config.toml` names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Own {
    name: String,
    id: String,
    package: PathBuf,
}

impl Own {
    /// The extension `name` (ASCII letters, digits and `-`, at most 32 bytes, no pinned
    /// extension's), whose developer key gives `id` (32 letters `a` to `p`, no pinned
    /// extension's), packed at `package` (absolute, at most 1,024 bytes, no NUL).
    ///
    /// # Errors
    ///
    /// Why it is refused, in words for the person.
    pub fn new(name: &str, id: &str, package: &Path) -> Result<Self, String> {
        let plain = !name.is_empty()
            && name.len() <= MOST_NAME
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
        if !plain {
            return Err(format!(
                "its name must be ASCII letters, digits and -, at most {MOST_NAME} bytes"
            ));
        }
        if EXTENSIONS.iter().any(|pinned| pinned.name == name) {
            return Err(format!("{name} is the name of an extension oso pins"));
        }
        if !is_id(id) {
            return Err("its id must be 32 letters from a to p".to_owned());
        }
        if EXTENSIONS.iter().any(|pinned| pinned.id == id) {
            return Err(format!("{id} is the ID of an extension oso pins"));
        }
        let bytes = package.as_os_str().as_bytes();
        if !package.is_absolute() || bytes.len() > MOST_PATH || bytes.contains(&0) {
            return Err(format!(
                "its package must be an absolute path of at most {MOST_PATH} bytes"
            ));
        }
        Ok(Self {
            name: name.to_owned(),
            id: id.to_owned(),
            package: package.to_owned(),
        })
    }

    /// Its name for the person.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The ID its developer key must give.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Where its package is.
    #[must_use]
    pub fn package(&self) -> &Path {
        &self.package
    }

    /// Its directory in a start's own, apart from every pinned extension's name.
    pub(super) fn dir_name(&self) -> String {
        format!("own-{}", self.id)
    }
}

/// Whether `id` is an extension's ID: 32 letters `a` to `p`.
fn is_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Verifies `own`'s package now, its proofs only, unpacking nothing: what
/// `browser-extensions-reload` asks before it restarts oso (ADR 0311). Its manifest is read at
/// the browser's next start, which may still refuse it. It reads the whole package, so only on
/// a worker thread.
///
/// # Errors
///
/// Why it is refused, in words for the person.
pub fn verify_own(own: &Own) -> Result<(), String> {
    let reading = open(own.package())?;
    crx::verify_reading(reading, own.id(), crx::Publishers::Own, None).map(|_| ())
}

/// Opens the package at `path` for one reading, at most [`MOST_PACKAGE`] bytes: a regular file,
/// not a link, that no other user can change, nor any directory or link on the way to it.
///
/// # Errors
///
/// Why it is refused, in words for the person.
pub(super) fn open(path: &Path) -> Result<io::Take<File>, String> {
    let unreadable = |e: io::Error| format!("the package could not be read: {e}");
    let itself = fs::symlink_metadata(path).map_err(unreadable)?;
    if itself.file_type().is_symlink() {
        return Err("its path ends in a link".to_owned());
    }
    if !itself.is_file() {
        return Err("its path names no file".to_owned());
    }
    let who = who_can_change(path).map_err(unreadable)?;
    if who.file != Writers::Nobody {
        return Err("another user can change the package".to_owned());
    }
    if who.way != Writers::Nobody {
        return Err("another user can change a directory on the way to the package".to_owned());
    }
    let file = File::open(path).map_err(unreadable)?;
    let opened = file.metadata().map_err(unreadable)?;
    if (opened.dev(), opened.ino()) != (who.metadata.dev(), who.metadata.ino()) {
        return Err("the package was replaced while it was looked at".to_owned());
    }
    if opened.len() > MOST_PACKAGE {
        return Err("the package is larger than 96 MiB".to_owned());
    }
    Ok(file.take(MOST_PACKAGE))
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
