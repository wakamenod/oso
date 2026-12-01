//! The files a fetch works with (ADR 0206, B7a and B5): a work directory of its own, removed
//! with what is in it, a lock that one instance holds at a time, a random name no other
//! instance takes, and a tree removed even where an archive made a directory read-only.
//!
//! Must not depend on: `fetch` or `run`; these only make and remove files.

use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// `bytes` in lowercase hex.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Opens or creates the lock file at `path`, private.
pub(crate) fn open_lock(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .mode(0o600)
        .open(path)
}

/// How long [`try_lock_briefly`] tries, and how often.
const LOCK_PATIENCE: Duration = Duration::from_millis(250);
const LOCK_POLL: Duration = Duration::from_millis(10);

/// Takes `file`'s lock if no one else holds it, trying again for [`LOCK_PATIENCE`]: whether it
/// was taken. A lock belongs to the open file, which a child forked by another thread shares
/// until it execs and its copy closes, so a lock just let go may look held for that moment.
pub(crate) fn try_lock_briefly(file: &fs::File) -> io::Result<bool> {
    let started = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(true),
            Err(fs::TryLockError::WouldBlock) if started.elapsed() < LOCK_PATIENCE => {
                std::thread::sleep(LOCK_POLL);
            }
            Err(fs::TryLockError::WouldBlock) => return Ok(false),
            Err(fs::TryLockError::Error(e)) => return Err(e),
        }
    }
}

/// 16 random hex digits, for a directory's name no other instance takes.
pub(crate) fn random_name() -> io::Result<String> {
    let mut random = [0_u8; 8];
    oso_platform::random::fill(&mut random)?;
    Ok(hex(&random))
}

/// Removes the directory at `path` and what is in it, links not followed, after letting its
/// owner change each directory inside, as an archive may have made one read-only.
pub(crate) fn remove_tree(path: &Path) -> io::Result<()> {
    let mut pending = vec![path.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let meta = fs::symlink_metadata(&dir)?;
        if !meta.is_dir() {
            continue;
        }
        let mode = meta.permissions().mode();
        if mode & 0o700 != 0o700 {
            fs::set_permissions(&dir, fs::Permissions::from_mode(mode | 0o700))?;
        }
        for item in fs::read_dir(&dir)? {
            let item = item?;
            if item.file_type()?.is_dir() {
                pending.push(item.path());
            }
        }
    }
    fs::remove_dir_all(path)
}

/// A work directory, removed with what is in it when dropped.
#[derive(Debug)]
pub(crate) struct Work {
    path: PathBuf,
}

impl Work {
    /// A new empty directory at `path`, private.
    pub(crate) fn create(path: PathBuf) -> io::Result<Self> {
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self { path })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // One that stays is removed as a leftover later.
        let _ = remove_tree(&self.path);
    }
}
