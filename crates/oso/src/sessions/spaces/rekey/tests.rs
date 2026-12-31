//! ADR 0204's migration of the spaces' and sessions' records: what is looked at, what takes a
//! volume's identity, and what keeps its own.
//!
//! Must not depend on: `app`; these use scratch directories of their own.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use oso_core::project::DirIdentity;

use super::*;
use crate::sessions::driver::Driver;
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::spaces::SpaceId;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    let dir = std::env::temp_dir().join(format!(
        "oso-lasting-{name}-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    Scratch(dir)
}

/// What a record kept of `path` before ADR 0204, under a device `shift` away from its own, as
/// after a restart of the machine that numbered its volume otherwise.
fn before(path: &Path, shift: u64) -> Member {
    let meta = fs::symlink_metadata(path).unwrap();
    Member {
        root: path.to_owned(),
        identity: Some(DirIdentity::Device {
            device: meta.dev() + shift,
            inode: meta.ino(),
        }),
        device: None,
    }
}

fn space(directory: &Path, members: Vec<Member>) -> Stored {
    let mut first = members.into_iter();
    let mut stored = Stored::of_repository(
        SpaceId::from_random([1; 16]),
        "s".into(),
        first.next().unwrap(),
        1,
    );
    stored.members.extend(first);
    let kept = before(directory, 2);
    stored.directory = Some(kept.root);
    stored.directory_identity = kept.identity;
    stored
}

fn session(reads: Vec<Member>) -> Remembered {
    Remembered {
        native: false,
        driver: Driver::Claude,
        conversation: None,
        id: SessionId::parse("00000000-0000-4000-8000-000000000001").unwrap(),
        name: "s".into(),
        directory: PathBuf::from("/w"),
        root: None,
        parent: None,
        origin: Origin::Person,
        pinned: false,
        archived: false,
        changed: 1,
        baseline: None,
        space: Default::default(),
        reads,
        model: None,
        wake: Default::default(),
    }
}

#[test]
fn each_device_kept_is_looked_at_once_and_a_volume_one_never() {
    let dir = scratch("kept");
    let (a, b) = (dir.0.join("a"), dir.0.join("b"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    let mut on_volume = before(&b, 0);
    on_volume.identity = Some(DirIdentity::Volume {
        volume: [1; 16],
        inode: 1,
    });
    let spaces = [space(&dir.0, vec![before(&a, 2), on_volume])];
    let sessions = [session(vec![before(&a, 2), Member::at(&b)])];
    let kept = kept_on_devices(&spaces, &sessions);
    let paths: Vec<&Path> = kept.iter().map(|(path, _)| path.as_path()).collect();
    assert_eq!(paths, [dir.0.as_path(), a.as_path()]);
}

#[cfg(target_os = "macos")]
#[test]
fn what_qualifies_takes_its_volumes_identity_in_every_record_and_the_rest_keep_theirs() {
    let dir = scratch("rekey");
    let (a, gone) = (dir.0.join("a"), dir.0.join("gone"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&gone).unwrap();
    let gone_kept = before(&gone, 2);
    fs::remove_dir(&gone).unwrap();
    let mut spaces = vec![space(&dir.0, vec![before(&a, 2), gone_kept.clone()])];
    let mut sessions = vec![session(vec![before(&a, 2)]), session(Vec::new())];
    let found = look(&kept_on_devices(&spaces, &sessions));
    assert_eq!(found.len(), 2, "the directory and a; not what is gone");
    assert_eq!(rekey(&mut spaces, &mut sessions, &found), (true, true));
    let now = |path: &Path| crate::git::dir_identity(path, &fs::symlink_metadata(path).unwrap());
    let device = |path: &Path| Some(fs::symlink_metadata(path).unwrap().dev());
    let stored = &spaces[0];
    assert_eq!(stored.directory_identity, now(&dir.0));
    assert_eq!(stored.directory_device, device(&dir.0));
    assert_eq!(stored.members[0].identity, now(&a));
    assert_eq!(stored.members[0].device, device(&a));
    assert_eq!(stored.members[1], gone_kept, "kept as it was");
    assert_eq!(sessions[0].reads[0].identity, now(&a));
    assert!(matches!(now(&a), Some(DirIdentity::Volume { .. })));
    // Once migrated, nothing is left to look at.
    assert!(
        kept_on_devices(&spaces[..], &sessions[..1]).len() == 1,
        "only what is gone"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn a_directory_made_again_in_its_place_is_not_migrated() {
    let dir = scratch("again");
    let a = dir.0.join("a");
    fs::create_dir(&a).unwrap();
    let kept = before(&a, 2);
    fs::remove_dir(&a).unwrap();
    fs::create_dir(&a).unwrap();
    let mut spaces = vec![space(&dir.0, vec![kept.clone()])];
    let found = look(&kept_on_devices(&spaces, &[]));
    rekey(&mut spaces, &mut [], &found);
    assert_eq!(spaces[0].members[0], kept);
}

/// ADR 0285: on Linux what qualifies, on its device still, takes its birth time in every
/// record, with no device written beside it; what is gone keeps its own.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_what_qualifies_takes_its_birth_time_in_every_record() {
    let dir = scratch("born");
    let (a, gone) = (dir.0.join("a"), dir.0.join("gone"));
    fs::create_dir(&a).unwrap();
    fs::create_dir(&gone).unwrap();
    if fs::symlink_metadata(&a).unwrap().created().is_err() {
        return;
    }
    let gone_kept = before(&gone, 0);
    fs::remove_dir(&gone).unwrap();
    let mut stored = space(&dir.0, vec![before(&a, 0), gone_kept.clone()]);
    stored.directory_identity = before(&dir.0, 0).identity;
    let mut spaces = vec![stored];
    let mut sessions = vec![session(vec![before(&a, 0)])];
    let found = look(&kept_on_devices(&spaces, &sessions));
    assert_eq!(found.len(), 2, "the directory and a; not what is gone");
    assert_eq!(rekey(&mut spaces, &mut sessions, &found), (true, true));
    let now = |path: &Path| crate::git::dir_identity(path, &fs::symlink_metadata(path).unwrap());
    let stored = &spaces[0];
    assert_eq!(stored.directory_identity, now(&dir.0));
    assert_eq!(stored.directory_device, None);
    assert_eq!(stored.members[0].identity, now(&a));
    assert_eq!(stored.members[0].device, None);
    assert_eq!(stored.members[1], gone_kept, "kept as it was");
    assert_eq!(sessions[0].reads[0].identity, now(&a));
    assert!(matches!(now(&a), Some(DirIdentity::Born { .. })));
}
