//! Files the agent channel never saves, though they are outside oso's configuration directory,
//! such as the hosts the person lets agents open or show them (ADR 0206): a save made for the
//! channel asks, on its saving thread right before it writes, whether its target is one of
//! them, by its directory and name and by device and inode, so that a link to one under
//! another name is caught as well.
//!
//! Must not depend on: the editor or `app`; this asks the file system only, about the files it
//! is given.

use std::io;
use std::path::Path;

use super::configuration::{named, resolved};

/// Whether a save to `target`, a path that may not exist yet, would write `file`: the path as
/// given or where it leads names `file` in its directory, the directory told by device and
/// inode and the name as a disk that ignores case compares it; or what it leads to is `file`,
/// by device and inode, as a hard link would be. A file that is not there is matched by its
/// name only.
///
/// # Errors
///
/// What the file system said, where it could not tell.
pub(super) fn is_file(target: &Path, file: &Path) -> io::Result<bool> {
    let resolved_target = resolved(target)?;
    for candidate in [named(target)?, resolved_target.clone()] {
        if same_name(&candidate, file) && same_directory(&candidate, file)? {
            return Ok(true);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let identity = |path: &Path| match std::fs::metadata(path) {
            Ok(meta) => Ok(Some((meta.dev(), meta.ino()))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        };
        if let (Some(target), Some(file)) = (identity(&resolved_target)?, identity(file)?) {
            return Ok(target == file);
        }
    }
    Ok(false)
}

/// Whether `a` and `b` end in the same name, as a disk that ignores case compares names of
/// plain ASCII.
fn same_name(a: &Path, b: &Path) -> bool {
    match (a.file_name(), b.file_name()) {
        (Some(a), Some(b)) => folded(a) == folded(b),
        _ => false,
    }
}

/// Whether the directories holding `a` and `b` are one, by device and inode where both are
/// there, and by resolved path otherwise.
fn same_directory(a: &Path, b: &Path) -> io::Result<bool> {
    let (Some(a), Some(b)) = (a.parent(), b.parent()) else {
        return Ok(false);
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let (Ok(a), Ok(b)) = (std::fs::metadata(a), std::fs::metadata(b)) {
            return Ok((a.dev(), a.ino()) == (b.dev(), b.ino()));
        }
    }
    Ok(resolved(a)? == resolved(b)?)
}

/// `name` as a disk that ignores case compares it, for names of plain ASCII: ASCII lowercased,
/// and the two other letters that fold into one (U+017F to `s`, U+212A to `k`).
fn folded(name: &std::ffi::OsStr) -> String {
    (name.to_string_lossy().chars())
        .map(|c| match c {
            '\u{17f}' => 's',
            '\u{212a}' => 'k',
            c => c.to_ascii_lowercase(),
        })
        .collect()
}

#[cfg(test)]
mod tests;
