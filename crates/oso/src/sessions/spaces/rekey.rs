//! ADR 0204's one migration (a rekeying) of the identities the spaces and sessions records keep: a space's
//! own directory, its repositories, and the directories a session also reads. Each kept as a
//! device and inode, which macOS may number otherwise after a restart of the machine, takes its
//! directory's volume identity in its place when the directory at its path qualifies
//! (`git::migrated`): a directory, no link, of the same inode, on its parent's device, on a
//! volume with a UUID. On Linux it takes the directory's birth time when it is a directory, no
//! link, of the same device and inode (ADR 0285). One that does not keeps what it had, and its
//! checks go on refusing it.
//!
//! Must not depend on: threads, the UI or `app`; [`look`] touches the disk, so it runs apart
//! from the sessions worker, which waits for it a little only (`worker::rekey_recalled`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use oso_core::project::DirIdentity;

use super::stored::{Member, Stored};
use crate::sessions::record::Remembered;

/// What the looks found: the identity each kept device and inode, at its path, takes, with the
/// device it is on now, which the record writes beside a volume's for builds before ADR 0204.
pub type Migrated = HashMap<(PathBuf, DirIdentity), (DirIdentity, u64)>;

/// The directories the records keep as a device and inode, each with what is kept of it, once.
pub fn kept_on_devices(spaces: &[Stored], sessions: &[Remembered]) -> Vec<(PathBuf, DirIdentity)> {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    let mut note = |path: &Path, identity: Option<DirIdentity>| {
        if let Some(identity @ DirIdentity::Device { .. }) = identity
            && seen.insert((path.to_owned(), identity))
        {
            kept.push((path.to_owned(), identity));
        }
    };
    for space in spaces {
        if let Some(directory) = &space.directory {
            note(directory, space.directory_identity);
        }
        for member in &space.members {
            note(&member.root, member.identity);
        }
    }
    for session in sessions {
        for read in &session.reads {
            note(&read.root, read.identity);
        }
    }
    kept
}

/// Looks at each of `kept` on the disk: the identity it takes, for those that qualify.
/// A path another machine's share or the automounter would answer is not looked at.
pub fn look(kept: &[(PathBuf, DirIdentity)]) -> Migrated {
    kept.iter()
        .filter(|(path, _)| !super::probe::far(path))
        .filter_map(|(path, identity)| {
            let now = crate::git::migrated(*identity, path)?;
            Some(((path.clone(), *identity), now))
        })
        .collect()
}

/// Puts what `migrated` says in place of each identity it names in `spaces` and `sessions`.
/// Whether each changed.
pub fn rekey(
    spaces: &mut [Stored],
    sessions: &mut [Remembered],
    migrated: &Migrated,
) -> (bool, bool) {
    let take = |path: &Path, identity: &mut Option<DirIdentity>, device: &mut Option<u64>| {
        let now = identity.and_then(|kept| migrated.get(&(path.to_owned(), kept)));
        if let Some(&(now, on)) = now {
            *identity = Some(now);
            // Only a volume's identity is written with the device it was read on (ADR 0204).
            *device = matches!(now, DirIdentity::Volume { .. }).then_some(on);
        }
        now.is_some()
    };
    let member = |member: &mut Member| take(&member.root, &mut member.identity, &mut member.device);
    let mut spaces_changed = false;
    for space in spaces.iter_mut() {
        if let Some(directory) = &space.directory {
            let (identity, device) = (&mut space.directory_identity, &mut space.directory_device);
            spaces_changed |= take(directory, identity, device);
        }
        for each in &mut space.members {
            spaces_changed |= member(each);
        }
    }
    let mut sessions_changed = false;
    for session in sessions.iter_mut() {
        for read in &mut session.reads {
            sessions_changed |= member(read);
        }
    }
    (spaces_changed, sessions_changed)
}

#[cfg(all(test, unix))]
mod tests;
