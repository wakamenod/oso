//! Folders of oso's own that stay for its next run (ADR 0360, step 6), as what they hold is slow to
//! make: each is locked while it is used, and only so many are kept.
//!
//! Must not depend on: the editor, or what a folder holds: it reads and writes the disk, so it
//! belongs on a thread.
//!
//! - **The one unused for longest goes first,** and one in use never does.
//! - One that goes gets another name before it is removed, so that nobody takes one half gone.
//! - What oso did not name, a link, and one that does not say when it was used stay.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use oso_platform::file_meta::Directory;
use oso_platform::privacy::PrivateDir;

use crate::sessions::record::{lock_file, replace_file};

/// The most removed at once, some hundred MB each.
const MAX_REMOVED: usize = 4;
/// How many letters a hash has.
const LETTERS: usize = 32;
const LOCK: &str = "lock";
/// Written at each use: its time says when that was.
const USED: &str = "used";
/// What the name of one that is being removed begins with.
const GOING: &str = "going-";
/// What a sweep locks beside the folders.
const SWEEPS: &str = "sweeps";
/// How often one that was removed just then is made anew.
const TRIES: usize = 3;

/// The folders of one kind.
pub(super) struct Shelf {
    /// Where they are, in the state directory.
    pub(super) directory: &'static str,
    /// The most a sweep leaves, but for those in use.
    pub(super) most: usize,
    /// How long one is kept after its last use, if only so long.
    pub(super) kept: Option<Duration>,
}

/// One of them, for this oso alone until it is dropped.
#[derive(Debug)]
pub(super) struct Taken {
    pub(super) dir: PrivateDir,
    _lock: File,
}

impl Shelf {
    /// The one called `name`, a hash, in the state directory `state`, made if need be.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::WouldBlock`] if another has it for longer than `wait`.
    pub(super) fn take(&self, state: &Path, name: &str, wait: Duration) -> io::Result<Taken> {
        let path = PrivateDir::open(state.join(self.directory))?
            .path()
            .join(name);
        for _ in 0..TRIES {
            let dir = PrivateDir::open(&path)?;
            let lock = lock_file(&dir, LOCK, wait)?
                .ok_or_else(|| io::Error::other("it cannot be locked"))?;
            // While this waited, the folder may have been taken away with the file it now holds.
            let there = fs::symlink_metadata(path.join(LOCK));
            let held = lock.metadata()?;
            if there.is_ok_and(|there| (there.dev(), there.ino()) == (held.dev(), held.ino())) {
                replace_file(&dir, USED, "used.part", "")?;
                return Ok(Taken { dir, _lock: lock });
            }
        }
        Err(io::ErrorKind::WouldBlock.into())
    }

    /// Removes those in `state` that are too old at `now`, and the oldest of too many.
    pub(super) fn sweep(&self, state: &Path, now: SystemTime) {
        let Ok(Some(all)) = PrivateDir::existing(state.join(self.directory)) else {
            return;
        };
        // One at a time: a second would take the next oldest for one too many.
        let Ok(Some(_sweeps)) = lock_file(&all, SWEEPS, Duration::ZERO) else {
            return;
        };
        let entries = fs::read_dir(all.path()).into_iter().flatten().flatten();
        let (mut going, mut there) = (Vec::new(), Vec::new());
        for name in entries.map(|entry| entry.file_name()) {
            if is_going(&name) {
                // One oso did not finish removing has no use any more.
                going.push((None, name));
            } else if let Some(used) = used_at(&all, &name) {
                there.push((Some(used), name));
            }
        }
        there.sort_unstable();
        let (mut count, mut removed) = (there.len(), 0);
        for (used, name) in going.into_iter().chain(there) {
            let stays = used.is_some_and(|used| count <= self.most && !self.is_old(used, now));
            // Those after it were used later.
            if stays || removed == MAX_REMOVED {
                break;
            }
            match remove(&all, &name, used) {
                Ok(true) => {
                    removed += 1;
                    count -= usize::from(used.is_some());
                }
                Ok(false) => {}
                Err(e) => log::warn!("an old folder of the previews was not removed: {e}"),
            }
        }
    }

    fn is_old(&self, used: SystemTime, now: SystemTime) -> bool {
        let since = now.duration_since(used).unwrap_or_default();
        self.kept.is_some_and(|kept| since > kept)
    }
}

/// Whether `name` is one of oso's.
fn is_hash(name: &str) -> bool {
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    name.len() == LETTERS && name.bytes().all(hex)
}

fn is_going(name: &OsStr) -> bool {
    let hash = name.to_str().and_then(|name| name.strip_prefix(GOING));
    hash.is_some_and(is_hash)
}

/// When the one called `name` was last used. `None` if it is none of oso's, or in any doubt.
fn used_at(all: &PrivateDir, name: &OsStr) -> Option<SystemTime> {
    let path = all.path().join(name);
    // Of the entries themselves: no link is followed.
    let found = |path: &Path| fs::symlink_metadata(path).ok();
    let own = name.to_str().is_some_and(is_hash) && found(&path)?.is_dir();
    let used = found(&path.join(USED)).filter(|used| own && used.is_file())?;
    used.modified().ok()
}

/// Removes `name`, last used at `found`, or half removed if that is `None`. It says whether it did:
/// one that is in use, or was used since, stays.
fn remove(all: &PrivateDir, name: &OsStr, found: Option<SystemTime>) -> io::Result<bool> {
    // One that others can write to is refused.
    let Some(own) = PrivateDir::existing(all.path().join(name))? else {
        return Ok(false);
    };
    let Ok(Some(lock)) = lock_file(&own, LOCK, Duration::ZERO) else {
        return Ok(false);
    };
    let mut going = name.to_owned();
    if found.is_some() {
        if used_at(all, name) != found {
            return Ok(false);
        }
        // Out of the way at once, as removing it takes long.
        going = OsString::from(GOING);
        going.push(name);
        fs::rename(own.path(), all.path().join(&going))?;
    }
    Directory::open(all.path())?.remove_tree(&going, &|| false, &mut || {})?;
    drop(lock);
    Ok(true)
}

#[cfg(test)]
mod tests;
