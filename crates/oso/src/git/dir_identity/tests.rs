//! What knows a directory again (ADR 0204): each kind compared as it was kept, a link never
//! the directory, and the migration of a device and inode by its inode.
//!
//! Must not depend on: `app`; these use scratch directories of their own.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use oso_core::project::DirIdentity;

use super::*;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!(
        "oso-dir-identity-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

/// The device and inode a record held before ADR 0204, with the device as `shift` moves it.
fn as_written_before(path: &Path, shift: u64) -> DirIdentity {
    let metadata = fs::symlink_metadata(path).unwrap();
    DirIdentity::Device {
        device: metadata.dev().wrapping_add(shift),
        inode: metadata.ino(),
    }
}

#[test]
fn a_kept_identity_is_compared_in_its_own_kind() {
    let dir = scratch("kind");
    let sub = dir.0.join("sub");
    fs::create_dir(&sub).unwrap();
    let device = as_written_before(&sub, 0);
    assert!(still_kept(device, &sub));
    assert!(
        !still_kept(as_written_before(&sub, 2), &sub),
        "another device"
    );
    let now = dir_identity_of(&sub).unwrap();
    assert!(still_kept(now, &sub));
    if cfg!(target_os = "macos") {
        assert!(matches!(now, DirIdentity::Volume { .. }), "{now:?}");
    } else {
        assert_eq!(now, device);
    }
    // Moved aside, not removed: a file system may give a removed directory's inode to the
    // next one made, as ext4 often does, and the new one would then look like the old.
    fs::rename(&sub, dir.0.join("old")).unwrap();
    assert!(!still_kept(now, &sub), "gone");
    fs::create_dir(&sub).unwrap();
    assert!(!still_kept(now, &sub), "made again");
    assert!(!still_kept(device, &sub), "made again");
}

#[test]
fn a_link_to_the_directory_is_not_it() {
    let dir = scratch("link");
    let sub = dir.0.join("sub");
    fs::create_dir(&sub).unwrap();
    let link = dir.0.join("link");
    std::os::unix::fs::symlink(&sub, &link).unwrap();
    let kept = dir_identity_of(&sub).unwrap();
    assert!(!still_kept(kept, &link));
    assert_eq!(
        migrated(as_written_before(&sub, 2), &link).map(|(now, _)| now),
        None
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_record_of_a_device_since_numbered_otherwise_is_migrated_by_its_inode() {
    let dir = scratch("migrated");
    let sub = dir.0.join("sub");
    fs::create_dir(&sub).unwrap();
    let now = dir_identity_of(&sub).unwrap();
    // As after a restart that numbered the volume otherwise, and as before one.
    assert_eq!(
        migrated(as_written_before(&sub, 2), &sub).map(|(now, _)| now),
        Some(now)
    );
    assert_eq!(
        migrated(as_written_before(&sub, 0), &sub).map(|(now, _)| now),
        Some(now)
    );
    // Another inode, a volume's identity already, and nothing there are not.
    let other = DirIdentity::Device {
        device: 1,
        inode: fs::symlink_metadata(&dir.0).unwrap().ino(),
    };
    assert_eq!(migrated(other, &sub).map(|(now, _)| now), None);
    assert_eq!(migrated(now, &sub).map(|(now, _)| now), None);
    let file = dir.0.join("file");
    fs::write(&file, b"x").unwrap();
    assert_eq!(
        migrated(as_written_before(&file, 2), &file).map(|(now, _)| now),
        None
    );
    let kept = as_written_before(&sub, 2);
    fs::remove_dir(&sub).unwrap();
    assert_eq!(migrated(kept, &sub).map(|(now, _)| now), None);
    fs::create_dir(&sub).unwrap();
    assert_eq!(migrated(kept, &sub).map(|(now, _)| now), None, "made again");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn elsewhere_nothing_is_migrated() {
    let dir = scratch("elsewhere");
    let sub = dir.0.join("sub");
    fs::create_dir(&sub).unwrap();
    assert_eq!(
        migrated(as_written_before(&sub, 2), &sub).map(|(now, _)| now),
        None
    );
}

/// A directory that can be gone through but not read cannot be opened for the volume's look:
/// it keeps its device and inode, which a record of a volume does not match, and is never left
/// with no identity, which would count as a system that has none.
#[test]
fn a_directory_the_look_cannot_open_keeps_its_device_and_inode() {
    use std::os::unix::fs::PermissionsExt;
    let dir = scratch("unread");
    let sub = dir.0.join("sub");
    fs::create_dir(&sub).unwrap();
    let readable = dir_identity_of(&sub).unwrap();
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o311)).unwrap();
    let unread = dir_identity_of(&sub);
    fs::set_permissions(&sub, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(unread, Some(as_written_before(&sub, 0)));
    if cfg!(target_os = "macos") {
        assert_ne!(unread, Some(readable), "a volume's identity is not matched");
    }
}
