//! The file a device's still goes through (ADR 0357, "The picture's file"), on the devices'
//! thread: made here, written by `simctl`, opened, and its name removed at once.
//!
//! Must not depend on: the editor, the UI thread or `simctl`'s calls: what writes is given.
//!
//! - Each oso process has a directory of its own, `device-stills/<pid>-<start time>` in the state
//!   directory, mode 0700. A start empties only those of dead processes.
//! - `simctl` makes files anyone may read, but keeps the mode of one that is there. So oso makes
//!   the file first, new and 0600, and checks what it opens afterwards.
//! - What is given is the open file, whose name is gone: it can be decoded again as its window
//!   changes size, and the system frees it as it closes, also after a crash.

use std::fs::{self, DirBuilder, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_platform::file_meta::open_regular_here;
use oso_platform::privacy::{PrivateDir, has_one_name, is_this_users};

/// The directory of every process's, in the state directory.
const DIRECTORY: &str = "device-stills";
/// The largest still read.
pub(super) const MAX_STILL: u64 = 32 * 1024 * 1024;
/// How far apart two readings of one process's start may be.
const SLACK: Duration = Duration::from_secs(2);
/// The most directories of other processes looked at.
const MAX_SWEPT: usize = 1000;

/// This process's directory, which goes as this is dropped.
#[derive(Debug)]
pub(super) struct Stills {
    directory: PathBuf,
    /// The number of the last still, its file's name.
    last: u64,
}

impl Stills {
    /// Empties what dead processes left under `state`, the state directory, and makes this
    /// process's directory there. `started` gives when a process started, none for one that is
    /// not there: `oso_platform::process::start_time`.
    ///
    /// # Errors
    ///
    /// If a directory is not private or could not be made, or is there already.
    pub(super) fn open(
        state: &Path,
        started: impl Fn(u32) -> io::Result<Option<SystemTime>>,
    ) -> io::Result<Self> {
        let all = PrivateDir::open(state.join(DIRECTORY))?;
        let pid = std::process::id();
        let start = started(pid)?.ok_or_else(|| io::Error::other("no start time"))?;
        sweep(all.path(), &started);
        let directory = all.path().join(name_of(pid, start));
        DirBuilder::new().mode(0o700).create(&directory)?;
        // From here on, so that a refusal removes what was made.
        let stills = Self { directory, last: 0 };
        PrivateDir::existing(&stills.directory)?
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(stills)
    }

    /// Has `write` write a still over a new file, and gives it open for reading, its name gone.
    ///
    /// # Errors
    ///
    /// `write`'s own, or why its file was not made or is not taken, by `failed`.
    pub(super) fn take<E>(
        &mut self,
        write: impl FnOnce(&Path) -> Result<(), E>,
        failed: impl Fn(io::Error) -> E,
    ) -> Result<File, E> {
        self.last += 1;
        let path = self.directory.join(self.last.to_string());
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(&failed)?;
        let written = write(&path);
        let opened = written.and_then(|()| open_written(&path).map_err(&failed));
        // Whatever came of it: a link goes, not what it leads to.
        let removed = fs::remove_file(&path).map_err(&failed);
        let file = opened?;
        removed?;
        Ok(file)
    }
}

impl Drop for Stills {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// The file at `path`, if it is what oso made and `simctl` wrote: a plain file with no other
/// name, this user's, 0600, not empty and not too large.
fn open_written(path: &Path) -> io::Result<File> {
    let refused = |why: &str| io::Error::other(format!("the still is not taken: {why}"));
    let Some((file, metadata)) = open_regular_here(path)? else {
        return Err(refused("no plain file is in its place"));
    };
    match judge(&metadata) {
        Some(why) => Err(refused(why)),
        None => Ok(file),
    }
}

/// Why a file is not read, if it is not.
fn judge(metadata: &Metadata) -> Option<&'static str> {
    if !is_this_users(metadata) || !has_one_name(metadata) {
        Some("another could have put it there")
    } else if metadata.mode() & 0o777 != 0o600 {
        Some("others may read it")
    } else if metadata.len() == 0 {
        Some("nothing was written")
    } else if metadata.len() > MAX_STILL {
        Some("it is too large")
    } else {
        None
    }
}

fn name_of(pid: u32, start: SystemTime) -> String {
    let since = start.duration_since(UNIX_EPOCH).unwrap_or_default();
    format!("{pid}-{}", since.as_micros())
}

/// The process and its start that a directory's name gives, if it is one [`name_of`] makes.
fn read_name(name: &str) -> Option<(u32, SystemTime)> {
    let (pid, micros) = name.split_once('-')?;
    let (pid, micros) = (pid.parse().ok()?, micros.parse().ok()?);
    let start = UNIX_EPOCH.checked_add(Duration::from_micros(micros))?;
    (name_of(pid, start) == name).then_some((pid, start))
}

/// Removes the directories in `all` of processes that are gone. One whose name is not oso's, or
/// whose process cannot be told, is left.
fn sweep(all: &Path, started: &impl Fn(u32) -> io::Result<Option<SystemTime>>) {
    let Ok(entries) = fs::read_dir(all) else {
        return;
    };
    for entry in entries.flatten().take(MAX_SWEPT) {
        let name = entry.file_name();
        let Some((pid, start)) = name.to_str().and_then(read_name) else {
            continue;
        };
        let gone = match started(pid) {
            Ok(None) => true,
            // Its number is another process's by now.
            Ok(Some(now)) => {
                let apart = (now.duration_since(start)).or_else(|_| start.duration_since(now));
                apart.is_ok_and(|apart| apart > SLACK)
            }
            Err(_) => false,
        };
        // A link, or one that is not private, is not opened, so it is left.
        if gone && let Ok(Some(directory)) = PrivateDir::existing(all.join(&name)) {
            let _ = fs::remove_dir_all(directory.path());
        }
    }
}

#[cfg(test)]
mod tests;
