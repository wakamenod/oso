//! What a process takes out of the control directory as it ends, or stops listening.
//!
//! Must not depend on: the files of other processes; those that are left behind are
//! [`ControlDir::remove_stale`](super::ControlDir::remove_stale)'s.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use super::{Socket, owner_pid, socket_of};

/// Removes this process's socket and files from the control directory when
/// dropped: all of them but its agent socket, which has its own guard, or only
/// the one file it names.
#[derive(Debug, Clone)]
pub struct CleanupGuard {
    pub(super) dir: PathBuf,
    pub(super) pid: u32,
    pub(super) only: Option<Only>,
}

/// What tells one socket file from another made in its place.
pub(super) fn identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

/// The one socket a guard removes: by name, and only while that name is still the file its
/// listener bound, so that an old guard never removes a newer listener's socket.
#[derive(Debug, Clone)]
pub(super) struct Only {
    pub(super) name: String,
    /// Device, inode and when the inode last changed: an inode number freed by one socket
    /// can be given at once to the next (Linux does), so the number alone tells nothing.
    pub(super) file: (u64, u64, i64, i64),
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if let Some(only) = &self.only {
            let path = self.dir.join(&only.name);
            if fs::symlink_metadata(&path).is_ok_and(|meta| identity(&meta) == only.file) {
                let _ = fs::remove_file(path);
            }
            return;
        }
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        // Every other socket has a guard of its own.
        let kept = |name: &str| socket_of(name).is_some_and(|(_, socket)| socket != Socket::Dev);
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && owner_pid(name) == Some(self.pid)
                && !kept(name)
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}
