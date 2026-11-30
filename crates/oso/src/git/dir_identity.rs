//! What knows a directory again (ADR 0114, ADR 0204): a trusted root, a space's repository or
//! its own directory, as a record keeps it. On macOS that is the directory's APFS volume's UUID
//! and its inode, which a restart of the machine keeps; elsewhere, and on another volume, its
//! device and inode, as every record held before ADR 0204. A kept identity is compared in its
//! own kind, so a record of a device and inode still knows its directory until it is migrated.
//!
//! Must not depend on: `app`, `dispatch` or winit; these look at the disk, so they run on a
//! worker.
//!
//! ADR 0204's migration takes a record of a device and inode as the directory at its path once,
//! when that is a directory, no link, of the same inode, on a volume with a UUID, and on the
//! same device still or, since macOS may have numbered the volume otherwise after a restart, on
//! its parent's device (no mount point) on the volume that holds the home directory: another
//! volume mounted anywhere on the way could hold any inode. The record is then written with the
//! volume's identity.

use std::fs::Metadata;
use std::path::Path;

use oso_core::project::DirIdentity;

/// What knows the directory at `path` again, as `metadata`, which did not follow a link,
/// describes it: its volume and inode where the system gives them, else its device and inode,
/// as when the volume's look fails or finds another directory there than `metadata` describes,
/// which a record of a volume then does not match. None where the system keeps no stable
/// identity (Windows).
pub(crate) fn dir_identity(path: &Path, metadata: &Metadata) -> Option<DirIdentity> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let device = DirIdentity::Device {
            device: metadata.dev(),
            inode: metadata.ino(),
        };
        if !metadata.is_dir() {
            return Some(device);
        }
        match oso_platform::file_meta::volume_identity(path) {
            Ok(Some((volume, inode))) if inode == metadata.ino() => {
                Some(DirIdentity::Volume { volume, inode })
            }
            Ok(_) | Err(_) => Some(device),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, metadata);
        None
    }
}

/// What knows the directory at `path`, not following a link, again, as [`dir_identity`] gives it.
pub(crate) fn dir_identity_of(path: &Path) -> Option<DirIdentity> {
    dir_identity(path, &std::fs::symlink_metadata(path).ok()?)
}

/// Whether what is at `path`, which `metadata` describes, not following a link, is the
/// directory `kept` names, in `kept`'s own kind: a device and inode by what `metadata` says, a
/// volume's by a look at the volume.
pub(crate) fn is_kept(kept: DirIdentity, path: &Path, metadata: &Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match kept {
            DirIdentity::Device { device, inode } => {
                metadata.dev() == device && metadata.ino() == inode
            }
            DirIdentity::Volume { volume, inode } => {
                metadata.is_dir()
                    && metadata.ino() == inode
                    && oso_platform::file_meta::volume_identity(path)
                        .is_ok_and(|now| now == Some((volume, inode)))
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (kept, path, metadata);
        false
    }
}

/// Whether what is at `path`, not following a link, is the directory `kept` names, as
/// [`is_kept`] has it.
pub(crate) fn still_kept(kept: DirIdentity, path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| is_kept(kept, path, &metadata))
}

/// The volume's identity that the directory at `path` takes in place of `kept`, a device and
/// inode written before ADR 0204, by its one migration: when what is at `path` is a directory,
/// no link, of `kept`'s inode, on a volume with a UUID, and on `kept`'s device still or on its
/// parent's on the home directory's volume. None for any other `kept`, and when the directory
/// does not qualify. With it, the device it is on now.
pub(crate) fn migrated(kept: DirIdentity, path: &Path) -> Option<(DirIdentity, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let DirIdentity::Device { device, inode } = kept else {
            return None;
        };
        let metadata = std::fs::symlink_metadata(path).ok()?;
        if !metadata.is_dir() || metadata.ino() != inode {
            return None;
        }
        let DirIdentity::Volume { volume, .. } = dir_identity(path, &metadata)? else {
            return None;
        };
        // On the same device it is the very directory, mount point or not. On another, only
        // the home directory's volume counts, not at a mount point: another volume, mounted
        // there or anywhere on the way, could hold any inode.
        if metadata.dev() != device {
            let parent = std::fs::symlink_metadata(path.parent()?).ok()?;
            let home = oso_platform::privacy::home()?;
            let home = oso_platform::file_meta::volume_identity(&home).ok()??;
            if parent.dev() != metadata.dev() || home.0 != volume {
                return None;
            }
        }
        Some((DirIdentity::Volume { volume, inode }, metadata.dev()))
    }
    #[cfg(not(unix))]
    {
        let _ = (kept, path);
        None
    }
}

#[cfg(all(test, unix))]
mod tests;
