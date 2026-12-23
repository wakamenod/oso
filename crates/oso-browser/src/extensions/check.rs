//! Fetching new versions of the extensions (ADR 0206, step B5), on the updater's thread: for
//! each extension `[browser] extensions` names, the store's update service is asked, with
//! `/usr/bin/curl` as the updater fetches, what its newest package is for oso's Chromium; a
//! version newer than the newest kept is fetched, checked against the answer's size and SHA-256,
//! verified as a CRX3 package with the pinned ID and the store's proof, and its manifest must
//! give the version offered. Then it is kept, and what it asks for that the version before did
//! not is told. An older or equal version is never taken.
//!
//! Must not depend on: `prepare`; this only fetches and keeps. Of the updater, it reads only
//! which CEF build `oso.app` holds.

use std::collections::BTreeSet;
use std::fs;
use std::io::Read as _;
use std::path::Path;
use std::time::SystemTime;

use super::answer::{self, Answer, MOST_ANSWER, Offer};
use super::manifest::Manifest;
use super::store::Store;
use super::{Extension, PUBLISHER, chromium_of, crx, unpack, wanted};
use crate::fetching::{Curl, Fetch, Work, hex};
use crate::update;

/// The most permissions added that are told.
const MOST_TOLD: usize = 64;

/// How long asking the service may take.
const ANSWER_SECONDS: u32 = 60;
/// How long fetching a package may take.
const PACKAGE_SECONDS: u32 = 600;

/// What a check found.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The versions fetched and verified, used from CEF's next start.
    pub fetched: Vec<Fetched>,
    /// Why an extension's check failed, each naming it.
    pub failed: Vec<String>,
    /// The extensions the store no longer has, by their names for the person: they are not
    /// loaded from the browser's next start.
    pub withdrawn: Vec<&'static str>,
}

/// A version fetched and verified.
#[derive(Debug, PartialEq, Eq)]
pub struct Fetched {
    /// The extension's name for the person.
    pub title: &'static str,
    /// The version.
    pub version: String,
    /// What it asks to reach that the version kept before did not, escaped, at most 64; empty for
    /// the first version kept; `None` when the version before could not be read to compare.
    pub added_permissions: Option<Vec<String>>,
}

/// Fetches and verifies the newest version of each extension `names` lists, for the Chromium of
/// the CEF build `oso.app` holds, into `browser`, the `browser/` directory under oso's state
/// directory. It waits for the network for minutes at most, so only on a worker thread.
///
/// # Errors
///
/// Why no extension could be checked, in words for the person: `oso.app` names no CEF build, or the
/// store or the lock could not be used. A failure with one extension is in [`Report::failed`]
/// instead.
pub fn check(browser: &Path, names: &[String], now: SystemTime) -> Result<Report, String> {
    let extensions = wanted(names);
    if extensions.is_empty() {
        return Ok(Report::default());
    }
    let chromium = installed_chromium()?;
    check_with(&Curl, browser, &chromium, &extensions, &[PUBLISHER], now)
}

/// The Chromium version of the CEF build `oso.app` holds, which the store is asked for.
fn installed_chromium() -> Result<String, String> {
    let cef = update::own_bundle()
        .and_then(|app| update::installed_version(&app))
        .ok_or("oso.app holds no CEF build yet, so no extension is fetched for it")?;
    chromium_of(&cef)
        .map(str::to_owned)
        .ok_or_else(|| "oso.app's CEF build does not name its Chromium".to_owned())
}

/// [`check`] of `extensions`, fetching with `fetcher`, proved by one of `publishers`.
pub(super) fn check_with(
    fetcher: &dyn Fetch,
    browser: &Path,
    chromium: &str,
    extensions: &[&Extension],
    publishers: &[[u8; 32]],
    now: SystemTime,
) -> Result<Report, String> {
    let state = |e: std::io::Error| format!("the extensions' directory cannot be used: {e}");
    let store = Store::open(browser).map_err(state)?;
    let _lock = (store.lock().map_err(state)?).ok_or("another oso is checking the extensions")?;
    let work = store.work(now).map_err(state)?;
    let mut checked = Report::default();
    for extension in extensions {
        match one(fetcher, &store, &work, extension, chromium, publishers) {
            Ok(Found::Fetched(fetched)) => checked.fetched.push(fetched),
            Ok(Found::Nothing) => {}
            Ok(Found::Withdrawn) => checked.withdrawn.push(extension.title),
            Err(why) => checked.failed.push(format!("{}: {why}", extension.title)),
        }
    }
    Ok(checked)
}

/// What one extension's check found.
enum Found {
    Fetched(Fetched),
    Nothing,
    Withdrawn,
}

/// Checks `extension`: what was fetched, if anything was new.
fn one(
    fetcher: &dyn Fetch,
    store: &Store,
    work: &Work,
    extension: &Extension,
    chromium: &str,
    publishers: &[[u8; 32]],
) -> Result<Found, String> {
    let asked = work.path().join(format!("{}.xml", extension.name));
    let address = answer::address(extension.id, chromium);
    fetcher.fetch(&address, MOST_ANSWER, ANSWER_SECONDS, &asked, &|_| {})?;
    let text = read_answer(&asked)?;
    let offer = match answer::read(&text, extension.id)? {
        Answer::Offer(offer) => offer,
        Answer::NoUpdate => {
            store.reinstate(extension).map_err(|e| e.to_string())?;
            return Ok(Found::Nothing);
        }
        Answer::Withdrawn => {
            store.withdraw(extension).map_err(|e| e.to_string())?;
            return Ok(Found::Withdrawn);
        }
    };
    store.reinstate(extension).map_err(|e| e.to_string())?;
    let kept = store.versions(extension).map_err(|e| e.to_string())?;
    if kept.first().is_some_and(|newest| offer.version <= *newest) {
        return Ok(Found::Nothing);
    }
    let package = work.path().join(format!("{}.crx", extension.name));
    let manifest = fetch_package(fetcher, work, extension, &offer, &package, publishers)?;
    if manifest.version().as_ref() != Some(&offer.version) {
        return Err("its manifest gives another version than the store".to_owned());
    }
    if manifest.has_key() {
        return Err("its manifest names a key of its own".to_owned());
    }
    // What the version kept before asked for, if it can still be read: only to tell.
    let before = kept.first().and_then(|newest| {
        let package = store.package(extension, newest);
        manifest_of(work, &package, extension.id, publishers, "before").ok()
    });
    let added_permissions = match (kept.first(), before) {
        (None, _) => Some(Vec::new()),
        (Some(_), None) => None,
        (Some(_), Some(before)) => {
            let had = before.permissions();
            let has: BTreeSet<String> = manifest.permissions();
            Some(has.difference(&had).take(MOST_TOLD).cloned().collect())
        }
    };
    let version = offer.version;
    store
        .keep(extension, &version, &package)
        .map_err(|e| e.to_string())?;
    Ok(Found::Fetched(Fetched {
        title: extension.title,
        version: version.to_string(),
        added_permissions,
    }))
}

/// Fetches the package `offer` names into `package`, checks it against the offer and verifies
/// it, and gives its manifest.
fn fetch_package(
    fetcher: &dyn Fetch,
    work: &Work,
    extension: &Extension,
    offer: &Offer,
    package: &Path,
    publishers: &[[u8; 32]],
) -> Result<Manifest, String> {
    fetcher.fetch(
        &offer.address,
        offer.size,
        PACKAGE_SECONDS,
        package,
        &|_| {},
    )?;
    let size = fs::symlink_metadata(package)
        .map_err(|e| e.to_string())?
        .len();
    if size != offer.size {
        return Err(format!(
            "its package has {size} bytes, and the store said {}",
            offer.size
        ));
    }
    let digest = oso_platform::signature::file_sha256(package).map_err(|e| e.to_string())?;
    if hex(&digest) != offer.sha256 {
        return Err("its package's SHA-256 is not the one the store gave".to_owned());
    }
    manifest_of(work, package, extension.id, publishers, extension.name)
}

/// The manifest of `package`, verified as the package of `id` while its archive is copied out,
/// then taken out alone into `work`.
fn manifest_of(
    work: &Work,
    package: &Path,
    id: &str,
    publishers: &[[u8; 32]],
    name: &str,
) -> Result<Manifest, String> {
    let zip = work.path().join(format!("{name}.zip"));
    let into = work.path().join(format!("{name}-manifest"));
    let _ = fs::remove_file(&zip);
    let _ = fs::remove_dir_all(&into);
    crx::verify(package, id, crx::Publishers::OneOf(publishers), Some(&zip))
        .map_err(|why| format!("its package was refused: {why}"))?;
    fs::create_dir(&into).map_err(|e| e.to_string())?;
    unpack::extract(&zip, &into, Some("manifest.json"))?;
    Manifest::read(&into)
}

/// The answer at `path`, as text.
fn read_answer(path: &Path) -> Result<String, String> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MOST_ANSWER + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MOST_ANSWER {
        return Err("the store's answer is too large".to_owned());
    }
    String::from_utf8(bytes).map_err(|_| "the store's answer is not plain text".to_owned())
}

#[cfg(test)]
#[path = "check_tests.rs"]
mod tests;
