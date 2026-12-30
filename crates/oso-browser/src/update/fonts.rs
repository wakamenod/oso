//! A theme's font, fetched after the person's yes and put into their fonts folder (ADR 0377).
//! The archive is an asset of a release of the private repository of dists, fetched as a dist
//! is; its id, its size and SHA-256 and those of each font are compiled in ([`packages`]), so
//! nothing the repository or the route says is trusted. It is unpacked into a work directory
//! that is private and checked to hold only what is expected ([`unpack`]), then its four fonts are placed
//! under their names, or none is, and nothing there is ever overwritten ([`place`]).
//!
//! Must not depend on: `whole`, `install`, `trial`, `list` or `self_fetch`; whether to ask the
//! person is the caller's to decide.

mod packages;
mod place;
mod unpack;

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use oso_platform::keychain::Item;

use super::progress::{Build, Progress, Teller};
use super::repository::{self, Asset, CurlUntil, Get};
use super::store::Store;
use crate::fetching::{Work, remove_tree};

pub use packages::Package;

use packages::PACKAGES;
use place::{Folder, Placed};

/// How long fetching an archive may take.
const ARCHIVE_SECONDS: u32 = 1800;

/// Where under `browser/` the README and licence texts of each installed family are kept.
const TEXTS: &str = "fonts";

/// Why a font was not installed, each in words for the person.
#[derive(Debug)]
pub enum FontError {
    /// Another oso checks for an update or installs.
    Busy,
    /// The person stopped it.
    Stopped,
    /// Anything else.
    Failed(String),
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => {
                f.write_str("another oso is checking for an update; try again in a minute")
            }
            Self::Stopped => f.write_str("stopped"),
            Self::Failed(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for FontError {}

/// What an install did.
#[derive(Debug, PartialEq, Eq)]
pub struct Installed {
    /// Where the README and the licence texts are.
    pub texts: PathBuf,
}

/// The package of the family named `family`, if there is one.
#[must_use]
pub fn font_package(family: &str) -> Option<&'static Package> {
    PACKAGES.iter().find(|package| package.family == family)
}

/// The private repository fonts come from, `OWNER/NAME`, as the keychain item names it: `None`
/// on a Mac with no such item, which can fetch none. It asks the person nothing, but waits for
/// the keychain, so never on the UI thread.
///
/// # Errors
///
/// Why the item could not be read.
pub fn font_repository() -> Result<Option<String>, String> {
    repository::token_repository()
}

/// Cleans up after installs that a crash cut short, and gives the families that are there in
/// part, which count as not installed: the files under temporary names go from the fonts folder
/// `folder`, and the fonts placed stay. It touches the disk, so never on the UI thread.
///
/// # Errors
///
/// If another oso holds the lock, or the record or a file could not be read or removed.
pub fn unfinished_fonts(browser: &Path, folder: &Path) -> Result<Vec<&'static str>, FontError> {
    if !place::has_record(browser) {
        return Ok(Vec::new());
    }
    let store = Store::open(browser).map_err(state)?;
    let _lock = store.lock().map_err(state)?.ok_or(FontError::Busy)?;
    place::recover(browser, folder, PACKAGES).map_err(FontError::Failed)
}

/// Fetches `package` with the token in the person's keychain, checks it, and puts its four
/// fonts into `folder`, their fonts folder, made if missing. Only after the person said yes:
/// the keychain may ask them about the token. `browser` is `browser/` under oso's state
/// directory. `tell` hears how far it is, and `stop` is asked whether to end it. It takes
/// minutes, so only on a worker thread.
///
/// # Errors
///
/// Why not. No font of this run is left in `folder` then, and no file that was there changed.
pub fn fetch_font(
    browser: &Path,
    folder: &Path,
    package: &'static Package,
    now: SystemTime,
    tell: &dyn Fn(Progress),
    stop: &dyn Fn() -> bool,
) -> Result<Installed, FontError> {
    let item = || repository::token_item().map_err(|e| e.to_string());
    let source = Source {
        get: &CurlUntil(stop),
        item: &item,
        stop,
    };
    fetch_with(&source, browser, folder, package, now, tell)
}

/// Where a font comes from: curl and the keychain, or stand-ins in the tests.
struct Source<'a> {
    get: &'a dyn Get,
    item: &'a dyn Fn() -> Result<Option<Item>, String>,
    stop: &'a dyn Fn() -> bool,
}

/// [`fetch_font`] from `source`.
fn fetch_with(
    source: &Source<'_>,
    browser: &Path,
    folder: &Path,
    package: &Package,
    now: SystemTime,
    tell: &dyn Fn(Progress),
) -> Result<Installed, FontError> {
    if (source.stop)() {
        return Err(FontError::Stopped);
    }
    let store = Store::open(browser).map_err(state)?;
    let _lock = store.lock().map_err(state)?.ok_or(FontError::Busy)?;
    place::recover(browser, folder, PACKAGES).map_err(FontError::Failed)?;
    let folder = Folder::open(folder).map_err(FontError::Failed)?;
    // Before anything is fetched: what would stop the install stops it now.
    folder.check_free(package).map_err(FontError::Failed)?;
    folder.check_names(package).map_err(FontError::Failed)?;
    let work = store.work(now).map_err(state)?;
    let teller = Teller::new(tell, Build::Font(package.family.to_owned()), package.size);
    let unpacked = fetched(source, &work, package, &teller).map_err(|why| {
        if (source.stop)() {
            FontError::Stopped
        } else {
            FontError::Failed(why)
        }
    })?;
    let texts = keep_texts(&store, &work, package, &unpacked)?;
    match folder.place(browser, package, &unpacked, source.stop) {
        Ok(Placed::All) => Ok(Installed { texts }),
        Ok(Placed::Stopped) => Err(FontError::Stopped),
        Err(why) => Err(FontError::Failed(why)),
    }
}

/// Fetches the archive of `package` into `work`, checks it and unpacks it there: the directory
/// that holds what it held, each file of it checked.
fn fetched(
    source: &Source<'_>,
    work: &Work,
    package: &Package,
    teller: &Teller<'_>,
) -> Result<PathBuf, String> {
    let id = package.asset.to_string();
    let item = (source.item)()
        .map_err(|e| {
            format!(
                "the keychain item {} could not be read: {e}",
                repository::TOKEN_SERVICE
            )
        })?
        .ok_or_else(|| format!("the keychain has no item {}", repository::TOKEN_SERVICE))?;
    let token = repository::access(&item.account, &item.secret)
        .map_err(|e| format!("the keychain item {}: {e}", repository::TOKEN_SERVICE))?;
    let archive = work.path().join("font.tar.xz");
    repository::fetch_asset(
        source.get,
        work.path(),
        &item.account,
        token,
        &Asset {
            id: &id,
            size: package.size,
            sha256: package.sha256,
            what: "the archive",
            of: "the one this oso expects",
            teller,
        },
        ARCHIVE_SECONDS,
        &archive,
    )?;
    teller.verifying(2);
    let into = work.path().join("unpacked");
    fs::create_dir(&into).map_err(|e| format!("the state directory: {e}"))?;
    let unpacked = unpack::unpack(&archive, package, &into)?;
    // Not needed any more; the work directory goes with the rest.
    let _ = fs::remove_file(&archive);
    Ok(unpacked)
}

/// Keeps the README and licence texts of `unpacked` in `browser/fonts/<folder>/`, in place of
/// those of an install before: they come with the fonts wherever they go.
fn keep_texts(
    store: &Store,
    work: &Work,
    package: &Package,
    unpacked: &Path,
) -> Result<PathBuf, FontError> {
    let kept = store.browser().join(TEXTS);
    match fs::create_dir(&kept) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(state(e)),
        _ => {}
    }
    let staged = work.path().join("texts");
    fs::create_dir(&staged).map_err(state)?;
    for name in [unpack::README, unpack::LICENSES] {
        fs::rename(unpacked.join(name), staged.join(name)).map_err(state)?;
    }
    let target = kept.join(package.folder);
    if fs::symlink_metadata(&target).is_ok() {
        remove_tree(&target).map_err(state)?;
    }
    fs::rename(&staged, &target).map_err(state)?;
    Ok(target)
}

/// oso's own directory failed.
fn state(e: io::Error) -> FontError {
    FontError::Failed(format!("oso's state directory cannot be used: {e}"))
}

#[cfg(test)]
mod tests;
