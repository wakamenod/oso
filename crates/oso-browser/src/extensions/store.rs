//! Where the browser's extensions are kept (ADR 0206, step B5), under `browser/` of the state
//! directory, every directory private (0700). `extensions/<name>/<version>.crx` holds the
//! packages as fetched and verified, the two newest of each, and nothing unpacked: a process
//! of the same user could change it, so every start verifies a package again and unpacks it
//! afresh. A check works in `extensions/fetch-<random>/`, removed once 2 hours old if an
//! instance that ended left it, and `extensions/lock` lets one check run at a time. A start of
//! CEF unpacks into `extensions-run/<random>/`, beside `<random>.lock`, which that instance holds
//! while it runs; a start removes the copies whose lock no one holds, since Chromium writes
//! into a loaded extension's directory.
//!
//! Must not depend on: `crx`, `answer` or `manifest`; it only keeps files.

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_platform::privacy::PrivateDir;

use super::{Extension, Version};
use crate::fetching::{Work, open_lock, random_name, remove_tree, try_lock_briefly};

/// How many packages of an extension are kept: the newest, and the one before should it fail.
const KEEP: usize = 2;
/// The prefix of a check's work directory.
const WORK: &str = "fetch-";
/// The prefix of a start's copies set aside, until they are deleted.
const GONE: &str = "gone-";
/// A work directory older than this was left by an instance that ended.
const LEFTOVER: Duration = Duration::from_secs(2 * 3600);
/// The mark of an extension the store no longer has.
const WITHDRAWN: &str = "withdrawn";
/// A package's file name's end.
const PACKAGE: &str = ".crx";

/// `browser/extensions/`.
#[derive(Debug)]
pub(super) struct Store {
    root: PrivateDir,
}

impl Store {
    /// Opens `browser/extensions/`, creating it private if missing.
    pub(super) fn open(browser: &Path) -> io::Result<Self> {
        PrivateDir::open(browser)?;
        Ok(Self {
            root: PrivateDir::open(browser.join("extensions"))?,
        })
    }

    /// Holds `extensions/lock` while the file lives: `None` while another instance does.
    pub(super) fn lock(&self) -> io::Result<Option<fs::File>> {
        let file = open_lock(&self.root.path().join("lock"))?;
        Ok(try_lock_briefly(&file)?.then_some(file))
    }

    /// The versions of `extension` kept, newest first.
    pub(super) fn versions(&self, extension: &Extension) -> io::Result<Vec<Version>> {
        let dir = self.root.path().join(extension.name);
        let list = match fs::read_dir(&dir) {
            Ok(list) => list,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut versions = Vec::new();
        for item in list {
            let item = item?;
            let name = item.file_name();
            let Some(version) = (name.to_str())
                .and_then(|name| name.strip_suffix(PACKAGE))
                .and_then(Version::parse)
            else {
                continue;
            };
            if item.file_type()?.is_file() {
                versions.push(version);
            }
        }
        versions.sort_by(|a, b| b.cmp(a));
        Ok(versions)
    }

    /// Marks `extension` as withdrawn from the store: none of its versions loads until the
    /// store offers it again.
    pub(super) fn withdraw(&self, extension: &Extension) -> io::Result<()> {
        PrivateDir::open(self.root.path().join(extension.name))?;
        fs::write(self.withdrawn_mark(extension), "")
    }

    /// Takes the mark off `extension`, which the store offers again.
    pub(super) fn reinstate(&self, extension: &Extension) -> io::Result<()> {
        match fs::remove_file(self.withdrawn_mark(extension)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Whether the store no longer has `extension`, as its last check found.
    pub(super) fn withdrawn(&self, extension: &Extension) -> bool {
        fs::symlink_metadata(self.withdrawn_mark(extension)).is_ok()
    }

    fn withdrawn_mark(&self, extension: &Extension) -> PathBuf {
        self.root.path().join(extension.name).join(WITHDRAWN)
    }

    /// Where `extension`'s package of `version` is kept.
    pub(super) fn package(&self, extension: &Extension, version: &Version) -> PathBuf {
        (self.root.path().join(extension.name)).join(format!("{version}{PACKAGE}"))
    }

    /// A new empty work directory, private, after removing those left over.
    pub(super) fn work(&self, now: SystemTime) -> io::Result<Work> {
        remove_old(self.root.path(), WORK, now);
        Work::create(self.root.path().join(format!("{WORK}{}", random_name()?)))
    }

    /// Keeps the verified `package` of `extension` as its `version`: gives false if it was
    /// there already. Then removes the packages but the newest [`KEEP`].
    pub(super) fn keep(
        &self,
        extension: &Extension,
        version: &Version,
        package: &Path,
    ) -> io::Result<bool> {
        PrivateDir::open(self.root.path().join(extension.name))?;
        let target = self.package(extension, version);
        if fs::symlink_metadata(&target).is_ok() {
            return Ok(false);
        }
        fs::rename(package, &target)?;
        for old in self.versions(extension)?.iter().skip(KEEP) {
            fs::remove_file(self.package(extension, old))?;
        }
        Ok(true)
    }
}

/// `browser/extensions-run/`, where one start's copies are unpacked.
#[derive(Debug)]
pub(super) struct Runs {
    root: PrivateDir,
}

/// One start's directory of copies, and the lock that keeps another start from removing it.
#[derive(Debug)]
pub(super) struct Run {
    path: PathBuf,
    _lock: fs::File,
}

impl Run {
    /// The directory.
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Runs {
    /// Opens `browser/extensions-run/`, creating it private if missing.
    pub(super) fn open(browser: &Path) -> io::Result<Self> {
        PrivateDir::open(browser)?;
        Ok(Self {
            root: PrivateDir::open(browser.join("extensions-run"))?,
        })
    }

    /// Sets aside the copies of starts whose lock no one holds, and deletes them on a thread of
    /// its own: a copy is a thousand files or more, which the first page need not wait for.
    pub(super) fn sweep(&self) {
        let aside = set_aside_unlocked(self.root.path());
        if aside.is_empty() {
            return;
        }
        let deleting = std::thread::Builder::new()
            .name("oso-browser-extensions-gone".into())
            .spawn(move || {
                for path in aside {
                    // One that stays is found and tried again by a later start.
                    let _ = remove_tree(&path);
                }
            });
        // Without the thread, they wait for a later start.
        drop(deleting);
    }

    /// A new empty directory for this start's copies, holding its lock, after [`Runs::sweep`].
    pub(super) fn start(&self) -> io::Result<Run> {
        self.sweep();
        let name = random_name()?;
        let lock = open_lock(&self.root.path().join(format!("{name}.lock")))?;
        if !try_lock_briefly(&lock)? {
            return Err(io::Error::other("a new run's lock is held"));
        }
        let path = self.root.path().join(&name);
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Run { path, _lock: lock })
    }
}

/// Renames, in `root`, the copies named by 16 hex digits whose `<name>.lock` no one holds to
/// `gone-<random>`, removing their lock, and gives those and any `gone-` left before, to delete.
/// A held lock is a live start's, so it is not waited for.
fn set_aside_unlocked(root: &Path) -> Vec<PathBuf> {
    let mut aside = Vec::new();
    let Ok(list) = fs::read_dir(root) else {
        return aside;
    };
    for item in list.flatten() {
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !item.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if name.strip_prefix(GONE).is_some_and(hex16) {
            aside.push(item.path());
            continue;
        }
        if !hex16(name) {
            continue;
        }
        let lock = root.join(format!("{name}.lock"));
        // Held while the copy is renamed, and let go as `file` drops after.
        let Ok(file) = open_lock(&lock) else {
            continue;
        };
        if !lock_soon(&file) {
            continue;
        }
        let Ok(gone) = random_name().map(|r| root.join(format!("{GONE}{r}"))) else {
            continue;
        };
        if fs::rename(item.path(), &gone).is_ok() {
            let _ = fs::remove_file(&lock);
            aside.push(gone);
        }
    }
    aside
}

/// Takes `file`'s lock if no one holds it, trying for 25 ms at most: a child another thread
/// forked shares the open file until it execs, so a lock let go may look held for that moment,
/// while a live start's is held for good and is not worth waiting for longer.
fn lock_soon(file: &fs::File) -> bool {
    for _ in 0..5 {
        match file.try_lock() {
            Ok(()) => return true,
            Err(fs::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            Err(fs::TryLockError::Error(_)) => return false,
        }
    }
    false
}

/// Whether `text` is 16 hex digits, as a random name is.
fn hex16(text: &str) -> bool {
    text.len() == 16 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Removes, in `root`, the directories named `<prefix><16 hex digits>` older than [`LEFTOVER`].
/// One that cannot be removed stays, for a later look.
fn remove_old(root: &Path, prefix: &str, now: SystemTime) {
    let Ok(list) = fs::read_dir(root) else {
        return;
    };
    for item in list.flatten() {
        let name = item.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let named = name.strip_prefix(prefix).is_some_and(hex16);
        if !named || !item.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let old = (item.metadata().and_then(|m| m.modified()))
            .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > LEFTOVER));
        if old {
            let _ = remove_tree(&item.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::SystemTime;

    use super::super::testing::{Scratch, TEST};
    use super::{Runs, Store};
    use crate::extensions::Version;

    #[test]
    fn packages_are_kept_newest_first_two_at_most() {
        let scratch = Scratch::new("extstore");
        let browser = scratch.path();
        let store = Store::open(browser).unwrap();
        let work = store.work(SystemTime::now()).unwrap();
        for (v, new) in [("1.0", true), ("1.10", true), ("1.9", true), ("1.9", false)] {
            let package = work.path().join("p.crx");
            fs::write(&package, v).unwrap();
            let kept = store.keep(&TEST, &Version::parse(v).unwrap(), &package);
            assert_eq!(kept.unwrap(), new, "{v}");
        }
        let versions: Vec<String> = (store.versions(&TEST).unwrap().iter())
            .map(ToString::to_string)
            .collect();
        assert_eq!(versions, ["1.10", "1.9"]);
        // Something that is no package is left alone.
        fs::write(browser.join("extensions/test/notes"), "").unwrap();
        assert_eq!(store.versions(&TEST).unwrap().len(), 2);
        drop(work);
    }

    #[test]
    fn a_start_removes_the_copies_no_one_holds_and_keeps_its_own() {
        let scratch = Scratch::new("extstore");
        let runs = Runs::open(scratch.path()).unwrap();
        let held = runs.start().unwrap();
        let left = runs.start().unwrap();
        let left_path = left.path().to_owned();
        drop(left);
        let third = runs.start().unwrap();
        assert!(held.path().is_dir(), "a held run stays");
        assert!(third.path().is_dir());
        assert!(!left_path.exists(), "a run no one holds goes");
        drop((held, third));
    }
}
