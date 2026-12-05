//! The temporary file a write fills before it goes in place: a new name in the file's own
//! directory, removed when dropped unless it was renamed, also on the way out of a panic.
//!
//! Must not depend on: `app`, winit or the GPU.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oso_platform::file_meta;

/// Every temporary file's name starts with this. It is hidden, says what it is, and
/// does not hold the file's own name, which could leave it too long for the system.
pub(super) const TEMPORARY_PREFIX: &str = ".oso-save-";

/// How many names to try before giving up on the directory.
const NAME_ATTEMPTS: u32 = 64;

/// Creates the file at `path`, which must not exist in any form. A link left there,
/// even to nothing, makes this fail and is not followed. `mode` means nothing on Windows.
pub(super) fn open_new(path: &Path, mode: u32) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    options.open(path)
}

/// Whether `text` is one or more ASCII digits.
pub(crate) fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether `name` has the exact form [`Temporary::create`] gives a file.
pub(crate) fn is_temporary_name(name: &str) -> bool {
    let middle = name
        .strip_prefix(TEMPORARY_PREFIX)
        .and_then(|rest| rest.strip_suffix(".tmp"));
    let parts = middle.map(|middle| middle.split('-').collect::<Vec<_>>());
    parts.is_some_and(|parts| parts.len() == 3 && parts.iter().all(|part| all_digits(part)))
}

/// A temporary file's name, removed when this is dropped unless it was renamed, also
/// on the way out of a panic.
pub(crate) struct Temporary {
    pub(super) path: PathBuf,
    renamed: bool,
}

impl Temporary {
    /// Creates a file with a new name beside nothing it could be mistaken for.
    pub(crate) fn create(directory: &Path, mode: u32) -> io::Result<(Self, File)> {
        Self::create_with(directory, |path| open_new(path, mode))
    }

    /// Creates a file with a new name, as [`Self::create`] does, with mode 0600 and granting
    /// nothing through an access list at any moment.
    pub(super) fn create_private(directory: &Path) -> io::Result<(Self, File)> {
        Self::create_with(directory, file_meta::create_private)
    }

    /// Creates a file through `open`, which must make a new one, and fail with `AlreadyExists` for
    /// a name already there.
    fn create_with(
        directory: &Path,
        open: impl Fn(&Path) -> io::Result<File>,
    ) -> io::Result<(Self, File)> {
        let stamp = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos());
        let process = std::process::id();
        for attempt in 0..NAME_ATTEMPTS {
            let name = format!("{TEMPORARY_PREFIX}{process}-{stamp}-{attempt}.tmp");
            let path = directory.join(name);
            match open(&path) {
                Ok(file) => {
                    let renamed = false;
                    return Ok((Self { path, renamed }, file));
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("could not find a free temporary name"))
    }

    /// The temporary name.
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn rename_over(mut self, target: &Path) -> io::Result<()> {
        fs::rename(&self.path, target)?;
        self.renamed = true;
        Ok(())
    }

    /// Puts the file at `target`, where nothing was when it was looked at, without replacing
    /// whatever has come there since: as a second name, which fails if the name is taken, and
    /// then without its own. A file system with no second names gets a rename, which has the
    /// moment between the look and the rename that a save has (ADR 0059).
    ///
    /// # Errors
    ///
    /// `AlreadyExists` if something has come to `target`, or why the file could not go there.
    pub(crate) fn put_where_nothing_is(mut self, target: &Path) -> io::Result<()> {
        match fs::hard_link(&self.path, target) {
            Ok(()) => {
                // The file is in place. Its own name goes here, and never as a drop does it,
                // which would take the list off the file now under `target` too.
                self.renamed = true;
                if let Err(e) = fs::remove_file(&self.path) {
                    log::warn!("a saved file kept its temporary name too: {e}");
                }
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
            Err(_) => self.rename_over(target),
        }
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // A list it was given can deny removing it, and only until that list is gone, which comes
        // after its mode is shut, so that it is never left more open.
        if !self.renamed && fs::remove_file(&self.path).is_err() {
            let _ = file_meta::clear_access_list_at(&self.path);
            let _ = fs::remove_file(&self.path);
        }
    }
}
