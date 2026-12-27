//! The file a device's still goes through (ADR 0357, "The picture's file"), on the devices'
//! thread: made here, written by `simctl`, opened, and its name removed at once.
//!
//! Must not depend on: the editor, the UI thread or `simctl`'s calls: what writes is given.
//!
//! - Each oso process has a directory of its own in `device-stills` in the state directory
//!   ([`ProcessDir`]).
//! - `simctl` makes files anyone may read, but keeps the mode of one that is there. So oso makes
//!   the file first, new and 0600, and checks what it opens afterwards.
//! - What is given is the open file, whose name is gone: it can be decoded again as its window
//!   changes size, and the system frees it as it closes, also after a crash.

use std::fs::{self, File, Metadata, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::time::SystemTime;

use oso_platform::file_meta::open_regular_here;
use oso_platform::privacy::{has_one_name, is_this_users};

use crate::app::process_dir::ProcessDir;

/// The directory of every process's, in the state directory.
const DIRECTORY: &str = "device-stills";
/// The largest still read.
pub(super) const MAX_STILL: u64 = 32 * 1024 * 1024;
/// This process's directory, which goes as this is dropped.
#[derive(Debug)]
pub(super) struct Stills {
    directory: ProcessDir,
    /// The number of the last still, its file's name.
    last: u64,
}

impl Stills {
    /// This process's directory of stills under `state`, the state directory, as
    /// [`ProcessDir::open`] makes it.
    ///
    /// # Errors
    ///
    /// As [`ProcessDir::open`].
    pub(super) fn open(
        state: &Path,
        started: impl Fn(u32) -> io::Result<Option<SystemTime>>,
    ) -> io::Result<Self> {
        let directory = ProcessDir::open(state.join(DIRECTORY), started)?;
        Ok(Self { directory, last: 0 })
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
        let path = self.directory.path().join(self.last.to_string());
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

#[cfg(test)]
mod tests;
