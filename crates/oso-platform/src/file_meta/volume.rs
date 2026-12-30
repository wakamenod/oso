//! What a directory keeps across a restart of the machine (ADR 0204): its volume's UUID and its
//! inode. A device number is not kept: macOS numbers its volumes as it mounts them, so the
//! same disk can come back under another one. Both are read from one opening of the directory,
//! never through a link. Only APFS gives them, which never gives an inode number twice: a FAT
//! or exFAT volume makes a directory's inode of where it lies, so one made again there could
//! take it. Only macOS has them for now; elsewhere there is none.
//!
//! Must not depend on: `control`, `privacy`, `process` or `text`.

use std::io;
use std::path::Path;

/// The volume's UUID and the inode of the directory at `path`, from one opening of it, which
/// must be a directory and no link; `None` where the volume is not APFS or has no UUID, or the
/// system gives none. It touches the disk, so it belongs off the UI thread.
#[cfg(target_os = "macos")]
pub(super) fn volume_identity(path: &Path) -> io::Result<Option<([u8; 16], u64)>> {
    use std::fs::OpenOptions;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

    let dir = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_NOCTTY)
        .open(path)?;
    let meta = dir.metadata()?;
    if !meta.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "not a directory",
        ));
    }
    if !on_apfs(&dir)? {
        return Ok(None);
    }
    let mut wanted = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    // The reply: its length, a `u32`, then the UUID's 16 bytes. Room to spare, as the system
    // may pad an attribute to a multiple of four.
    let mut reply = [0_u8; 32];
    // SAFETY: the descriptor is open for the call; `wanted` and `reply` are this frame's and
    // outlive it, and `reply`'s length is the size passed, which the call writes no further
    // than.
    let done = unsafe {
        libc::fgetattrlist(
            dir.as_raw_fd(),
            std::ptr::from_mut(&mut wanted).cast(),
            reply.as_mut_ptr().cast(),
            reply.len(),
            0,
        )
    };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(uuid_of(&reply).map(|volume| (volume, meta.ino())))
}

/// How many bytes this user can still write to the volume of the directory at `path`. It touches
/// the disk, so it belongs off the UI thread.
#[cfg(all(feature = "browser", target_os = "macos"))]
pub(super) fn free_space(path: &Path) -> io::Result<u64> {
    let volume = volume_of(&std::fs::File::open(path)?)?;
    Ok(volume.f_bavail.saturating_mul(u64::from(volume.f_bsize)))
}

/// Whether the open `dir` is on an APFS volume.
#[cfg(target_os = "macos")]
fn on_apfs(dir: &std::fs::File) -> io::Result<bool> {
    let volume = volume_of(dir)?;
    let name: Vec<u8> = (volume.f_fstypename.iter())
        .take_while(|&&c| c != 0)
        .map(|&c| c.cast_unsigned())
        .collect();
    Ok(name == b"apfs")
}

/// What the system says of the volume the open `dir` is on.
#[cfg(target_os = "macos")]
fn volume_of(dir: &std::fs::File) -> io::Result<libc::statfs> {
    use std::os::fd::AsRawFd;
    let mut volume = std::mem::MaybeUninit::<libc::statfs>::zeroed();
    // SAFETY: the descriptor is open for the call, and `volume` is this frame's, as large as
    // the `statfs` the call writes.
    if unsafe { libc::fstatfs(dir.as_raw_fd(), volume.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the call succeeded, so it wrote the whole of `volume`; it was zeroed before.
    Ok(unsafe { volume.assume_init() })
}

/// Elsewhere there is no identity that a restart keeps yet: Linux and Windows are a later
/// step (ADR 0204).
#[cfg(not(target_os = "macos"))]
pub(super) fn volume_identity(_path: &Path) -> io::Result<Option<([u8; 16], u64)>> {
    Ok(None)
}

/// The UUID in `reply`, as `getattrlist` writes it: its length, then the bytes; none when the
/// length is short or the UUID is all zeros, as a volume with none gives.
#[cfg_attr(
    not(target_os = "macos"),
    allow(dead_code, reason = "macOS only, and tests")
)]
fn uuid_of(reply: &[u8]) -> Option<[u8; 16]> {
    let length = u32::from_ne_bytes(reply.get(..4)?.try_into().ok()?);
    if usize::try_from(length).ok()? < 4 + 16 {
        return None;
    }
    let uuid: [u8; 16] = reply.get(4..20)?.try_into().ok()?;
    (uuid != [0; 16]).then_some(uuid)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(length: u32, uuid: [u8; 16]) -> Vec<u8> {
        let mut bytes = length.to_ne_bytes().to_vec();
        bytes.extend_from_slice(&uuid);
        bytes
    }

    #[test]
    fn a_reply_gives_its_uuid_and_none_for_zeros_or_a_short_one() {
        let uuid = [7; 16];
        assert_eq!(uuid_of(&reply(20, uuid)), Some(uuid));
        assert_eq!(uuid_of(&reply(20, [0; 16])), None, "a volume with no UUID");
        assert_eq!(uuid_of(&reply(19, uuid)), None, "a short reply");
        assert_eq!(uuid_of(&reply(20, uuid)[..19]), None, "a cut buffer");
    }

    #[cfg(target_os = "macos")]
    mod on_macos {
        use std::fs;
        use std::os::unix::fs::MetadataExt;

        use super::super::volume_identity;

        fn scratch(name: &str) -> std::path::PathBuf {
            let dir = std::env::temp_dir().join(format!(
                "oso-volume-{name}-{}-{:?}",
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            dir
        }

        #[test]
        fn two_directories_on_one_volume_share_its_uuid_with_their_own_inodes() {
            let dir = scratch("two");
            let (a, b) = (dir.join("a"), dir.join("b"));
            fs::create_dir(&a).unwrap();
            fs::create_dir(&b).unwrap();
            let (va, ia) = volume_identity(&a).unwrap().expect("APFS has a UUID");
            let (vb, ib) = volume_identity(&b).unwrap().unwrap();
            assert_eq!(va, vb);
            assert_eq!(ia, fs::symlink_metadata(&a).unwrap().ino());
            assert_eq!(ib, fs::symlink_metadata(&b).unwrap().ino());
            assert_ne!(ia, ib);
            fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn a_directory_made_again_at_its_path_has_another_inode() {
            let dir = scratch("again");
            let sub = dir.join("sub");
            fs::create_dir(&sub).unwrap();
            let before = volume_identity(&sub).unwrap().unwrap();
            fs::remove_dir(&sub).unwrap();
            fs::create_dir(&sub).unwrap();
            let after = volume_identity(&sub).unwrap().unwrap();
            assert_eq!(before.0, after.0);
            assert_ne!(before.1, after.1);
            fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn a_volume_that_is_not_apfs_gives_none() {
            // `devfs`, which every Mac mounts at `/dev`.
            assert_eq!(volume_identity(std::path::Path::new("/dev")).unwrap(), None);
        }

        #[test]
        fn a_link_or_a_file_is_refused() {
            let dir = scratch("refused");
            let sub = dir.join("sub");
            fs::create_dir(&sub).unwrap();
            let link = dir.join("link");
            std::os::unix::fs::symlink(&sub, &link).unwrap();
            let file = dir.join("file");
            fs::write(&file, b"x").unwrap();
            assert!(volume_identity(&link).is_err(), "a link is not followed");
            assert!(volume_identity(&file).is_err(), "a file is no directory");
            assert!(volume_identity(&dir.join("gone")).is_err());
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}
