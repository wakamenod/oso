//! Where the updater keeps what it fetched (ADR 0206, "Where CEF lives"): `browser/` and
//! `browser/cef/` under the state directory, both private (0700). A verified build is
//! `cef/<version>/`, holding its tarball as fetched (`<distribution>.tar.bz2`), `source.sha256`
//! (`<sha256>  <tarball's name>`, as `shasum` writes it), `entry` (the list's line, to show, not
//! to trust) and `pending` (empty: not yet installed into `oso.app`), the layout `just
//! cef-unpack` writes too. Installing checks the tarball against the list again and takes the
//! framework out of it afresh, so nothing unpacked is kept. `cef/bad` names versions never to fetch
//! again, one a line. Work happens in `browser/fetch-<random>/`, a new empty directory, renamed
//! into `cef/` once verified; a build removed is first renamed to `browser/gone-<random>/`, so
//! that a copy reading `cef/` never sees it half gone. `browser/lock` lets one instance check
//! at a time.
//!
//! Must not depend on: `fetch`, `unpack`, `sign`, `note`, `trial` or `install`.

use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_platform::privacy::PrivateDir;

use super::hex;
use super::list::{Entry, Version, distribution};

/// The prefix of a work directory's name.
const WORK: &str = "fetch-";

/// The prefix of a removed build's name, until it is deleted.
const GONE: &str = "gone-";

/// A work directory older than this is left over from an instance that ended during a fetch:
/// curl's and tar's time is bounded well below it.
const LEFTOVER: Duration = Duration::from_secs(2 * 3600);

/// How many verified builds not marked bad are kept: the newest, and the one before for a
/// rollback.
const KEEP: usize = 2;

/// The most of `cef/bad` read.
const BAD_LIMIT: u64 = 64 << 10;

/// `browser/` and `browser/cef/`, opened as private directories.
#[derive(Debug)]
pub(super) struct Store {
    browser: PrivateDir,
    cef: PrivateDir,
}

impl Store {
    /// Opens `browser`, and `cef/` in it, creating them private if missing.
    pub(super) fn open(browser: &Path) -> io::Result<Self> {
        let browser = PrivateDir::open(browser)?;
        let cef = PrivateDir::open(browser.path().join("cef"))?;
        Ok(Self { browser, cef })
    }

    /// Holds `browser/lock` for as long as the file lives, so that one instance checks at a
    /// time: `None` while another holds it.
    pub(super) fn lock(&self) -> io::Result<Option<fs::File>> {
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .open(self.browser.path().join("lock"))?;
        Ok(try_lock_briefly(&file)?.then_some(file))
    }

    /// The versions `cef/bad` names.
    pub(super) fn bad(&self) -> io::Result<Vec<String>> {
        let mut bytes = Vec::new();
        match fs::File::open(self.cef.path().join("bad")) {
            Ok(file) => {
                file.take(BAD_LIMIT).read_to_end(&mut bytes)?;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        Ok(String::from_utf8_lossy(&bytes)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_owned)
            .collect())
    }

    /// Adds `version` to `cef/bad`, so that it is never fetched or installed again.
    pub(super) fn mark_bad(&self, version: &str) -> io::Result<()> {
        if self.bad()?.iter().any(|b| b == version) {
            return Ok(());
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(self.cef.path().join("bad"))?;
        io::Write::write_all(&mut file, format!("{version}\n").as_bytes())
    }

    /// Takes the `pending` mark off `version`, now installed.
    pub(super) fn installed(&self, version: &str) -> io::Result<()> {
        match fs::remove_file(self.cef.path().join(version).join("pending")) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// The versions in `cef/` still marked `pending`, newest first.
    pub(super) fn pending(&self) -> io::Result<Vec<Version>> {
        Ok(self
            .versions()?
            .into_iter()
            .filter(|v| {
                fs::symlink_metadata(self.cef.path().join(v.as_str()).join("pending"))
                    .is_ok_and(|m| m.is_file())
            })
            .collect())
    }

    /// `cef/`.
    pub(super) fn cef(&self) -> &Path {
        self.cef.path()
    }

    /// `browser/`.
    pub(super) fn browser(&self) -> &Path {
        self.browser.path()
    }

    /// The verified builds in `cef/`, newest first: directories named as a version that hold
    /// its tarball as a file. Anything else there is left alone.
    pub(super) fn versions(&self) -> io::Result<Vec<Version>> {
        let mut versions = Vec::new();
        for item in fs::read_dir(self.cef.path())? {
            let item = item?;
            let Some(version) = item.file_name().to_str().and_then(Version::parse) else {
                continue;
            };
            let name = format!("{}.tar.bz2", distribution(version.as_str()));
            let tarball = fs::symlink_metadata(item.path().join(name));
            if item.file_type()?.is_dir() && tarball.is_ok_and(|m| m.is_file()) {
                versions.push(version);
            }
        }
        versions.sort_by(|a, b| b.cmp(a));
        Ok(versions)
    }

    /// A new empty work directory, private, after removing those left over.
    pub(super) fn work(&self, now: SystemTime) -> io::Result<Work> {
        self.remove_leftovers(now);
        let path = self
            .browser
            .path()
            .join(format!("{WORK}{}", random_name()?));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Work { path })
    }

    /// Removes removed builds, and work directories older than [`LEFTOVER`]. One that cannot
    /// be removed stays, and is tried again next time.
    fn remove_leftovers(&self, now: SystemTime) {
        let Ok(list) = fs::read_dir(self.browser.path()) else {
            return;
        };
        for item in list.flatten() {
            let name = item.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let named = |prefix: &str| {
                name.strip_prefix(prefix)
                    .is_some_and(|r| r.len() == 16 && r.bytes().all(|b| b.is_ascii_hexdigit()))
            };
            let old = || {
                item.metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > LEFTOVER))
            };
            let dir = item.file_type().is_ok_and(|t| t.is_dir());
            if dir && (named(GONE) || (named(WORK) && old())) {
                // One that stays is tried again by a later check.
                let _ = remove_tree(&item.path());
            }
        }
    }

    /// Keeps the verified `tarball` of `entry` in `cef/<version>/`, marked pending, through
    /// `work`. Gives false if that version was there already. Installing it into `oso.app` is
    /// a later step's.
    pub(super) fn keep_pending(
        &self,
        work: &Work,
        tarball: &Path,
        entry: &Entry,
    ) -> io::Result<bool> {
        let built = work.path.join(format!("build-{}", entry.version));
        fs::DirBuilder::new().mode(0o700).create(&built)?;
        fs::rename(tarball, built.join(entry.file_name()))?;
        let source = format!("{}  {}\n", entry.sha256, entry.file_name());
        fs::write(built.join("source.sha256"), source)?;
        fs::write(built.join("entry"), format!("{}\n", entry.line))?;
        fs::write(built.join("pending"), "")?;
        let target = self.cef.path().join(entry.version.as_str());
        if fs::symlink_metadata(&target).is_ok() {
            return Ok(false);
        }
        match fs::rename(&built, &target) {
            Ok(()) => Ok(true),
            // Another instance won the race.
            Err(_) if fs::symlink_metadata(&target).is_ok() => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Removes the verified builds but the newest [`KEEP`] of those not in `bad`, renaming
    /// each out of `cef/` before deleting it. A build in `bad` counts for nothing, and goes
    /// once older than those kept.
    pub(super) fn prune(&self, bad: &[String]) -> io::Result<()> {
        let mut kept = 0;
        for version in self.versions()? {
            let is_bad = bad.iter().any(|b| b == version.as_str());
            if !is_bad && kept < KEEP {
                kept += 1;
                continue;
            }
            if is_bad && kept < KEEP {
                continue;
            }
            let aside = self
                .browser
                .path()
                .join(format!("{GONE}{}", random_name()?));
            fs::rename(self.cef.path().join(version.as_str()), &aside)?;
            remove_tree(&aside)?;
        }
        Ok(())
    }
}

/// How long [`try_lock_briefly`] tries, and how often.
const LOCK_PATIENCE: Duration = Duration::from_millis(250);
const LOCK_POLL: Duration = Duration::from_millis(10);

/// Takes `file`'s lock if no one else holds it, trying again for [`LOCK_PATIENCE`]: whether it
/// was taken. A lock belongs to the open file, which a child forked by another thread shares
/// until it execs and its copy closes, so a lock just let go may look held for that moment.
pub(super) fn try_lock_briefly(file: &fs::File) -> io::Result<bool> {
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
fn random_name() -> io::Result<String> {
    let mut random = [0_u8; 8];
    oso_platform::random::fill(&mut random)?;
    Ok(hex(&random))
}

/// Removes the directory at `path` and what is in it, links not followed, after letting its
/// owner change each directory inside, as an archive may have made one read-only.
pub(super) fn remove_tree(path: &Path) -> io::Result<()> {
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
pub(super) struct Work {
    path: PathBuf,
}

impl Work {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        // One that stays is removed as a leftover by a later check.
        let _ = remove_tree(&self.path);
    }
}
