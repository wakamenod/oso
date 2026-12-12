//! What knows a directory again (ADR 0114, ADR 0204): a trusted root, a space's repository or
//! its own directory, as a record keeps it. On macOS that is the directory's APFS volume's UUID
//! and its inode, which a restart of the machine keeps; on Linux its device, inode and birth
//! time, as ext4 gives a removed directory's inode to the next one made (ADR 0285); elsewhere,
//! and where there is no volume or birth time, its device and inode, as every record held
//! before ADR 0204. A kept identity is compared in its own kind, so a record of a device and
//! inode still knows its directory until it is migrated.
//!
//! Must not depend on: `app`, `dispatch` or winit; these look at the disk, so they run on a
//! worker.
//!
//! ADR 0204's migration takes a record of a device and inode as the directory at its path once,
//! when that is a directory, no link, of the same inode, on a volume with a UUID, and on the
//! same device still or, since macOS may have numbered the volume otherwise after a restart, on
//! its parent's device (no mount point) on the volume that holds the home directory: another
//! volume mounted anywhere on the way could hold any inode. The record is then written with the
//! volume's identity. On Linux the same migration takes a record of a device and inode as the
//! directory at its path once, when that is a directory, no link, of the same device and inode,
//! with a birth time, which the record then keeps (ADR 0285).

use std::fs::Metadata;
use std::path::Path;

use oso_core::project::DirIdentity;

/// What knows the directory at `path` again, as `metadata`, which did not follow a link,
/// describes it: its volume and inode where the system gives them, its device, inode and birth
/// time on Linux where the file system gives one, else its device and inode,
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
            Ok(_) | Err(_) => Some(with_birth(device, metadata)),
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, metadata);
        None
    }
}

/// Whether this system migrates a record of a device and inode: to a volume's identity on
/// macOS (ADR 0204), to one with a birth time on Linux (ADR 0285).
pub(crate) const MIGRATES: bool = cfg!(any(target_os = "macos", target_os = "linux"));

/// `device`, a directory's device and inode as `metadata` gives them, with its birth time on
/// Linux, where the file system gives one (ADR 0285).
#[cfg(unix)]
fn with_birth(device: DirIdentity, metadata: &Metadata) -> DirIdentity {
    match (device, birth(metadata)) {
        (DirIdentity::Device { device, inode }, Some(born)) if cfg!(target_os = "linux") => {
            DirIdentity::Born {
                device,
                inode,
                born,
            }
        }
        _ => device,
    }
}

/// When the file `metadata` describes was made, in nanoseconds since the Unix epoch, where the
/// file system gives it: `statx`'s birth time on Linux.
#[cfg(unix)]
fn birth(metadata: &Metadata) -> Option<u64> {
    let since = metadata
        .created()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH);
    u64::try_from(since.ok()?.as_nanos()).ok()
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
            // One whose birth time cannot be read now is not the one kept (ADR 0285).
            DirIdentity::Born {
                device,
                inode,
                born,
            } => {
                metadata.is_dir()
                    && metadata.dev() == device
                    && metadata.ino() == inode
                    && birth(metadata) == Some(born)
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

/// The identity that the directory at `path` takes in place of `kept`, a device and inode
/// written before ADR 0204 or ADR 0285, by its one migration: when what is at `path` is a
/// directory, no link, of `kept`'s inode, and either on a volume with a UUID, on `kept`'s device
/// still or on its parent's on the home directory's volume, or, on Linux, on `kept`'s device
/// with a birth time. None for any other `kept`, and when the directory does not qualify. With
/// it, the device it is on now.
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
        let volume = match dir_identity(path, &metadata)? {
            DirIdentity::Volume { volume, .. } => volume,
            now @ DirIdentity::Born { device: on, .. } => {
                return (on == device).then_some((now, on));
            }
            DirIdentity::Device { .. } => return None,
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
