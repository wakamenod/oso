//! oso's CEF updater, its fetching and verifying half (ADR 0206, "Updates and signing", step
//! B7): reads the list of builds on the repository's `cef-builds` branch, chooses the newest
//! stable build that serves oso's API version, fetches it from Spotify's host with
//! `/usr/bin/curl`, checks its size and SHA-256 against the list, extracts the framework with
//! `/usr/bin/tar`, and keeps it in `browser/cef/<version>/`, marked pending. The caller runs
//! [`check`] on a worker thread about once a day; it reads and writes the disk and waits for
//! the network for minutes at most. Installing a kept build (step B7b): [`stage`] makes a
//! signed copy `oso.app.new`, [`swap_in`] puts it in place at `oso-restart`, [`Trial`] marks
//! its first `CefInitialize`, [`startup`] rolls back one that never returned, and
//! [`roll_back`] is the person's own rollback. In a distribution made by `just dist`
//! ([`is_distribution`], ADR 0205), which is updated as a whole app, a check only reads the list
//! and nothing is staged.
//!
//! Must not depend on: `crate`, the root, which only wires.

mod install;
mod list;
mod note;
mod repository;
mod sign;
mod store;
mod trial;
mod unpack;
mod whole;

pub use install::{
    DISTRIBUTION_SAYS, Step, Waiting, confirm, installed_version, is_distribution, own_bundle,
    stage, waiting,
};
pub use note::{Identity, own_identity};
pub use repository::TOKEN_SERVICE;
pub use trial::{
    Startup, Swapped, Trial, installed_by_oso, release_trial, roll_back, startup, swap_in,
};
pub use whole::{AppBuild, AppError, AppReport, check_app, dist_number, stage_app, waiting_app};

use std::fmt;
use std::fs;
use std::io::{self, Read as _};
use std::path::Path;
use std::time::SystemTime;

use crate::fetching::{Curl, Fetch, Work, hex};
use crate::loader::API_VERSION;

use list::{BUILD_LIMIT, Entry, LIST_LIMIT};
use store::Store;

/// The list of builds, on the repository's `cef-builds` branch.
const LIST: &str = "https://raw.githubusercontent.com/wakamenod/oso/cef-builds/cef-builds.txt";

/// How long fetching the list may take.
const LIST_SECONDS: u32 = 60;

/// How long fetching a build may take.
const BUILD_SECONDS: u32 = 900;

const DAY: u64 = 86_400;

/// How many builds one check tries, newest first, when one fails to verify: a newer build that
/// never verifies does not hold back the one before it.
const MOST_TRIES: usize = 2;

/// The framework's name in the distribution's `Release/` and in `cef/<version>/`.
const FRAMEWORK: &str = "Chromium Embedded Framework.framework";

/// What a check found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// The version fetched and verified by this check, now waiting to be installed.
    pub fetched: Option<String>,
    /// The build oso has: the one `oso.app` holds, as its `Contents/Resources/cef-version`
    /// says, or, in a bundle that does not say, the newest verified build kept and not bad.
    pub kept: Option<String>,
    /// When the kept build is no longer the newest of those that serve oso's API version: the
    /// newest of them, and how many whole days ago the first build newer than the kept one was
    /// listed. ADR 0206 says so louder after 7 days, as Chromium's fixes for an older build
    /// stop.
    pub behind: Option<(String, u64)>,
    /// The newest stable build, when it no longer serves oso's API version: oso itself needs
    /// updating.
    pub beyond: Option<String>,
    /// Why fetching or verifying the chosen build failed, after the list was read: the rest of
    /// the report still holds, so that a build left behind is said when updates fail.
    pub failed: Option<String>,
    /// How many lines of the list broke its format and were skipped.
    pub broken_lines: usize,
    /// This oso is a distribution (ADR 0205): the check read the list only, fetched no build,
    /// and a newer build needs a newer oso.
    pub whole_app: bool,
    /// The SHA-256 of the tarball of the CEF this oso's bundle holds, when `just dist` took a
    /// build oso's maintainers made in place of a CDN one (ADR 0266), so that the person can
    /// tell which kind they run.
    pub self_built: Option<String>,
}

/// Why a check failed, or the chosen build was not kept. Each says so in words for the
/// person.
#[derive(Debug)]
pub enum UpdateError {
    /// `browser/` under the state directory could not be used.
    State(io::Error),
    /// The list or the build could not be fetched.
    Fetch(String),
    /// The list could not be read, or names no build at all.
    List(String),
    /// The build is not the one the list names.
    Verify(String),
    /// The framework could not be taken out of the build, or was refused.
    Unpack(String),
    /// Another instance is checking.
    Busy,
}

impl fmt::Display for UpdateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::State(e) => write!(f, "the browser's state directory cannot be used: {e}"),
            Self::Fetch(why) => write!(f, "fetching failed: {why}"),
            Self::List(why) => write!(f, "the list of builds is unusable: {why}"),
            Self::Verify(why) => write!(f, "the build was refused: {why}"),
            Self::Unpack(why) => write!(f, "the build could not be unpacked: {why}"),
            Self::Busy => f.write_str("another oso is checking for an update"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Checks for a new CEF build and fetches and verifies it into `browser`, the `browser/`
/// directory under oso's state directory, created private if missing. `now` dates the report.
/// It takes minutes at most, so only on a worker thread.
///
/// # Errors
///
/// Why the check failed before the list was read, as an [`UpdateError`]. A failure with the
/// chosen build is in [`Report::failed`] instead. What was half fetched is removed.
pub fn check(browser: &Path, now: SystemTime) -> Result<Report, UpdateError> {
    check_with(&Curl, browser, now, install::own_bundle().as_deref())
}

/// [`check`], fetching with `fetcher`, for the bundle `app` this oso came from, if any. In a
/// distribution it only reads the list: what it reports goes by the build the bundle holds.
fn check_with(
    fetcher: &dyn Fetch,
    browser: &Path,
    now: SystemTime,
    app: Option<&Path>,
) -> Result<Report, UpdateError> {
    let whole_app = app.is_some_and(install::is_distribution);
    let store = Store::open(browser).map_err(UpdateError::State)?;
    let _lock = store
        .lock()
        .map_err(UpdateError::State)?
        .ok_or(UpdateError::Busy)?;
    let work = store.work(now).map_err(UpdateError::State)?;
    let list_path = work.path().join("cef-builds.txt");
    fetcher
        .fetch(LIST, LIST_LIMIT, LIST_SECONDS, &list_path)
        .map_err(UpdateError::Fetch)?;
    let text = read_list(&list_path)?;
    let (entries, broken_lines) = list::parse(&text);
    if entries.is_empty() {
        return Err(UpdateError::List("it names no build".to_owned()));
    }
    let bad = store.bad().map_err(UpdateError::State)?;
    let api = u32::try_from(API_VERSION).unwrap_or(0);
    let kept = kept_newest(&store, &bad)?;
    let mut report = Report {
        broken_lines,
        whole_app,
        ..Report::default()
    };
    let tried = if whole_app { 0 } else { MOST_TRIES };
    for entry in list::newer(&entries, api, &bad, kept.as_ref())
        .into_iter()
        .take(tried)
    {
        match fetch_build(fetcher, &store, &work, entry) {
            Ok(true) => report.fetched = Some(entry.version.to_string()),
            Ok(false) => {}
            Err(e) => {
                add_failure(&mut report, format!("CEF {}: {e}", entry.version));
                continue;
            }
        }
        break;
    }
    drop(work);
    if let Err(e) = store.prune(&bad) {
        add_failure(
            &mut report,
            format!("older builds could not be removed: {e}"),
        );
    }
    // The build `oso.app` holds, once an install says it; until then the newest kept.
    let held = app
        .and_then(install::installed_version)
        .and_then(|v| list::Version::parse(&v));
    let kept = held.or(kept_newest(&store, &bad)?);
    report.behind = kept
        .as_ref()
        .and_then(|kept| list::behind(&entries, api, &bad, kept))
        .map(|(newest, since)| {
            let days = seconds(now).saturating_sub(since) / DAY;
            (newest.version.to_string(), days)
        });
    report.kept = kept.map(|kept| kept.to_string());
    report.self_built = app.and_then(install::self_built);
    report.beyond = list::beyond(&entries, api).map(|e| e.version.to_string());
    Ok(report)
}

/// Adds `why` to what `report` says failed.
fn add_failure(report: &mut Report, why: String) {
    report.failed = Some(match report.failed.take() {
        Some(failed) => format!("{failed}; {why}"),
        None => why,
    });
}

/// The newest verified build kept that `bad` does not name.
fn kept_newest(store: &Store, bad: &[String]) -> Result<Option<list::Version>, UpdateError> {
    let kept = store.versions().map_err(UpdateError::State)?;
    Ok(kept
        .into_iter()
        .find(|v| !bad.iter().any(|b| b == v.as_str())))
}

/// The list at `path`, as text.
fn read_list(path: &Path) -> Result<String, UpdateError> {
    let file = fs::File::open(path).map_err(|e| UpdateError::List(e.to_string()))?;
    let mut bytes = Vec::new();
    file.take(LIST_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| UpdateError::List(e.to_string()))?;
    if bytes.len() as u64 > LIST_LIMIT {
        return Err(UpdateError::List("it is too large".to_owned()));
    }
    if !bytes.is_ascii() {
        return Err(UpdateError::List("it is not ASCII".to_owned()));
    }
    String::from_utf8(bytes).map_err(|e| UpdateError::List(e.to_string()))
}

/// Fetches the build of `entry` into `work`, verifies it, takes its framework out once to check
/// it, and keeps the tarball. Gives false if another instance kept it meanwhile. What a failure
/// left in `work` is removed at once, as a build is hundreds of megabytes.
fn fetch_build(
    fetcher: &dyn Fetch,
    store: &Store,
    work: &Work,
    entry: &Entry,
) -> Result<bool, UpdateError> {
    let tarball = work.path().join(entry.file_name());
    let unpacked = work.path().join(format!("unpack-{}", entry.version));
    let kept = check_build(fetcher, entry, &tarball, &unpacked);
    // The framework was taken out only to check it.
    let _ = fs::remove_dir_all(&unpacked);
    if let Err(e) = kept {
        let _ = fs::remove_file(&tarball);
        return Err(e);
    }
    store
        .keep_pending(work, &tarball, entry)
        .map_err(UpdateError::State)
}

/// Fetches the build of `entry` into `tarball`, checks it against the list, and takes the
/// framework out into `unpacked` to check it.
fn check_build(
    fetcher: &dyn Fetch,
    entry: &Entry,
    tarball: &Path,
    unpacked: &Path,
) -> Result<(), UpdateError> {
    let limit = entry.size.min(BUILD_LIMIT);
    fetcher
        .fetch(&entry.address, limit, BUILD_SECONDS, tarball)
        .map_err(UpdateError::Fetch)?;
    let size = fs::symlink_metadata(tarball)
        .map_err(|e| UpdateError::Verify(e.to_string()))?
        .len();
    if size != entry.size {
        return Err(UpdateError::Verify(format!(
            "it has {size} bytes, and the list says {}",
            entry.size
        )));
    }
    let digest = oso_platform::signature::file_sha256(tarball)
        .map_err(|e| UpdateError::Verify(e.to_string()))?;
    if hex(&digest) != entry.sha256 {
        return Err(UpdateError::Verify(
            "its SHA-256 is not the one the list gives".to_owned(),
        ));
    }
    fs::create_dir(unpacked).map_err(UpdateError::State)?;
    let distribution = list::distribution(entry.version.as_str());
    unpack::unpack(tarball, &distribution, unpacked).map_err(UpdateError::Unpack)?;
    Ok(())
}

/// `now` in seconds since the epoch, 0 before it.
fn seconds(now: SystemTime) -> u64 {
    now.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests;
