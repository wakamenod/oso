//! A directory in the state directory that one oso process has for itself, for files that go with
//! it: a device's stills (ADR 0357) and the previews' drawings (ADR 0360).
//!
//! Must not depend on: the editor, the UI thread, or what the files are: it reads and writes the
//! disk, so it belongs on a thread.
//!
//! - It is `<pid>-<start time>`, mode 0700, and goes as this is dropped.
//! - A start empties only those of dead processes: after a crash, what one left.

use std::fs::{self, DirBuilder};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_platform::privacy::{PrivateDir, is_this_users};

/// How far apart two readings of one process's start may be.
const SLACK: Duration = Duration::from_secs(2);
/// The most directories of other processes looked at.
const MAX_SWEPT: usize = 1000;

/// This process's directory, which goes with all that is in it as this is dropped.
#[derive(Debug)]
pub(super) struct ProcessDir(PathBuf);

impl ProcessDir {
    /// Empties what dead processes left in `all`, and makes this process's directory there.
    /// `started` gives when a process started, none for one that is not there:
    /// `oso_platform::process::start_time`.
    ///
    /// # Errors
    ///
    /// If a directory is not private or could not be made, or is there already.
    pub(super) fn open(
        all: PathBuf,
        started: impl Fn(u32) -> io::Result<Option<SystemTime>>,
    ) -> io::Result<Self> {
        let all = PrivateDir::open(all)?;
        let pid = std::process::id();
        let start = started(pid)?.ok_or_else(|| io::Error::other("no start time"))?;
        sweep(all.path(), &started);
        let directory = all.path().join(name_of(pid, start));
        DirBuilder::new().mode(0o700).create(&directory)?;
        // From here on, so that a refusal removes what was made.
        let own = Self(directory);
        PrivateDir::existing(&own.0)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        Ok(own)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ProcessDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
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
        // `all` is private, so only this user puts anything in it, and a link is left. The mode is not
        // asked for: Gradle, as it ends, makes the directory again after oso removed it, as 0755.
        let path = all.join(&name);
        let whole = |found: fs::Metadata| found.is_dir() && is_this_users(&found);
        if gone && fs::symlink_metadata(&path).is_ok_and(whole) {
            let _ = fs::remove_dir_all(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;
    use crate::saver::tests::Scratch;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// This process, started at 1000 s, and process 7, at 500 s; 8 cannot be told.
    fn table(pid: u32) -> io::Result<Option<SystemTime>> {
        match pid {
            7 => Ok(Some(at(500))),
            8 => Err(io::Error::other("not said")),
            _ if pid == std::process::id() => Ok(Some(at(1000))),
            _ => Ok(None),
        }
    }

    #[test]
    fn a_start_empties_only_what_dead_processes_left() {
        let scratch = Scratch::new("process-dir-sweep");
        let all = PrivateDir::open(scratch.path().join("all")).unwrap();
        let make = |name: &str| {
            let dir = all.path().join(name);
            DirBuilder::new().mode(0o700).create(&dir).unwrap();
            fs::write(dir.join("1"), "a file").unwrap();
        };
        let (dead, again) = (name_of(9, at(400)), name_of(7, at(100)));
        let (runs, unsure) = (name_of(7, at(500)), name_of(8, at(500)));
        for name in [&dead, &again, &runs, &unsure, "a person's", "9-0400000000"] {
            make(name);
        }
        let loose = fs::Permissions::from_mode(0o755);
        fs::set_permissions(all.path().join(&dead), loose).unwrap();
        let link = all.path().join(name_of(10, at(400)));
        symlink(all.path().join("a person's"), &link).unwrap();
        let own = ProcessDir::open(all.path().to_owned(), table).unwrap();
        let mode = fs::metadata(own.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        for gone in [&dead, &again] {
            assert!(!all.path().join(gone).exists(), "{gone}");
        }
        for kept in [&runs, &unsure, "a person's", "9-0400000000"] {
            assert!(all.path().join(kept).join("1").exists(), "{kept}");
        }
        assert!(link.is_symlink());
        // Another of this process's is not made over the one there.
        assert!(ProcessDir::open(all.path().to_owned(), table).is_err());
        let path = own.path().to_owned();
        fs::write(path.join("2"), "a file").unwrap();
        drop(own);
        assert!(!path.exists(), "it goes with what is in it");
    }
}
