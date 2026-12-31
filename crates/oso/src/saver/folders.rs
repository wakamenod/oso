//! The folders a save makes first, if they are not there: those a snippet of the person's own goes in
//! (ADR 0383). The caller says which they are, for the person's saves alone.
//!
//! Must not depend on: the editor or `app`; it makes the folders it is given, each in one that is
//! there, and never one on the way to them.

use std::fs::{self, DirBuilder};
use std::io;
use std::path::{Path, PathBuf};

/// Makes each of `folders`, the outer one first, that is not there.
pub(super) fn make_all(folders: &[PathBuf]) -> io::Result<()> {
    folders.iter().try_for_each(|folder| make(folder))
}

/// Makes `folder` for this user alone, unless it, or a link there, leads to one.
fn make(folder: &Path) -> io::Result<()> {
    let name = folder.file_name().unwrap_or_default().display();
    match fs::metadata(folder) {
        Ok(found) if found.is_dir() => return Ok(()),
        Ok(_) => return Err(io::Error::other(format!("{name} is no folder"))),
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        Err(_) => {}
    }
    if fs::symlink_metadata(folder).is_ok() {
        return Err(io::Error::other(format!(
            "{name} is a link that leads nowhere"
        )));
    }
    let mut builder = DirBuilder::new();
    // Never the ones on the way to it.
    builder.recursive(false);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Err(io::Error::other(format!(
            "the folder that {name} goes in does not exist"
        ))),
        // Another program made it meanwhile: the save finds out what it is.
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        made => made,
    }
}

#[cfg(all(test, unix))]
mod tests;
