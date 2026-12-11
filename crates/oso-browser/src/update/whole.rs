//! A dist updating itself as a whole app (ADR 0212), step 2: fetching and verifying a newer
//! dist, which then waits; installing it is step 3's. Only a dist runs it: a bundle that holds
//! the `distribution` mark, whose `CFBundleVersion` is its build number and whose signature
//! names a team. The token and the private repository come from one generic password in the person's
//! keychain ([`TOKEN_SERVICE`]: its account is `OWNER/NAME`, its password the token). The token
//! goes to `api.github.com` alone, in curl's configuration on its standard input. The index is
//! read through the contents API, with no redirect; the zip's address is the one redirect a
//! release asset answers with, taken only to `release-assets.githubusercontent.com`, and
//! fetched without the token. The zip must be the index line's size and SHA-256; it is unpacked
//! by `/usr/bin/tar` into a new private directory and walked as a framework is; the app must be
//! signed strictly, with its nested code, by this process's own team as oso, notarized, taken by
//! `spctl` as a notarized Developer ID, its Mach-Os with exactly ADR 0206's Developer ID
//! entitlements; and its `Info.plist` and `cef-version` must say what the index line says, with
//! a number above this install's and a CEF not older. A build that passes waits in
//! `browser/dist/<N>/`.
//!
//! Must not depend on: `trial`; only `stage` touches `oso.app.new`, and nothing here `oso.app`.

mod answer;
mod index;
mod kept;
mod stage;

pub use stage::stage_app;

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use oso_platform::keychain::{self, Secret};
use oso_platform::signature::{self, Signer};

use super::list::Version;
use super::sign::{self, IDENTIFIER};
use super::store::Store;
use super::{install, unpack};
use crate::fetching::{Ended, TAR, hex, run, run_said, tar_arguments};

use answer::{
    ASSETS, Answer, days_since_epoch, is_assets_address, is_repository, is_token, parse_headers,
    request,
};
use index::Line;
use kept::{keep, number, plist_string, prune, read_bad, read_limited, read_plist, waiting_in};

/// The keychain item's service: its account names the private repository, `OWNER/NAME`, and
/// its password is the token.
pub const TOKEN_SERVICE: &str = "io.github.wakamenod.oso.dists";

/// GitHub's API, the one host the token goes to.
const API: &str = "https://api.github.com";
/// How long fetching the index, or the asset's redirect, may take.
const SMALL_SECONDS: u32 = 60;
/// The most the asset's answer, a redirect, may hold.
const REDIRECT_LIMIT: u64 = 64 << 10;
/// How long fetching the zip may take.
const ZIP_SECONDS: u32 = 1800;
/// The most of an answer's headers read.
const HEADERS_LIMIT: u64 = 64 << 10;
/// From how many days before the token expires oso says so.
const WARN_DAYS: i64 = 14;
/// The most bytes in the unpacked app, and in what tar writes: a dist is about 400 MB.
const MOST_BYTES: u64 = 2 << 30;
/// How long tar, or spctl, may take.
const MOST_TIME: Duration = Duration::from_secs(600);
/// `browser/dist/`, where a verified dist waits.
pub(super) const DIR: &str = "dist";
/// The system's spctl, never one on `PATH`.
const SPCTL: &str = "/usr/sbin/spctl";

/// A dist the index lists, or one that waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppBuild {
    /// Its number, the N of `dist-N`.
    pub number: u32,
    /// oso's version.
    pub version: String,
    /// Its CEF.
    pub cef: String,
    /// Its zip's SHA-256, in lowercase hex.
    pub sha256: String,
}

impl From<&Line> for AppBuild {
    fn from(line: &Line) -> Self {
        Self {
            number: line.number,
            version: line.version.clone(),
            cef: line.cef.as_str().to_owned(),
            sha256: line.sha256.clone(),
        }
    }
}

/// What a check of the private repository found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppReport {
    /// This install's number.
    pub own: u32,
    /// The newest dist the index lists.
    pub newest: Option<AppBuild>,
    /// A newer dist, verified by this check or an earlier one, waiting to be installed.
    pub waiting: Option<AppBuild>,
    /// Whether the waiting dist was verified by this check.
    pub fetched: bool,
    /// How many days are left before the token expires, as GitHub said, once at most
    /// [`WARN_DAYS`].
    pub token_days: Option<i64>,
    /// Why fetching or verifying the newest dist failed, after the index was read.
    pub failed: Option<String>,
}

/// Why a check could not read the index.
#[derive(Debug)]
pub enum AppError {
    /// This oso is not a dist with a build number and a team.
    NotADist,
    /// The keychain holds no item for [`TOKEN_SERVICE`].
    NoToken,
    /// The keychain item could not be read, or does not fit.
    Keychain(String),
    /// Another oso holds `browser/lock`.
    Busy,
    /// The state directory could not be used.
    State(io::Error),
    /// The index could not be fetched or read.
    Index(String),
}

impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotADist => f.write_str("this oso is not a dist that updates itself"),
            Self::NoToken => write!(
                f,
                "the keychain holds no token for the dists' repository (service {TOKEN_SERVICE})"
            ),
            Self::Keychain(why) => write!(f, "the token could not be read: {why}"),
            Self::Busy => f.write_str("another oso is checking or installing"),
            Self::State(e) => write!(f, "the state directory could not be used: {e}"),
            Self::Index(why) => write!(f, "the index of dists could not be read: {why}"),
        }
    }
}

impl std::error::Error for AppError {}

/// What the running dist is.
#[derive(Debug, Clone)]
pub(super) struct Own {
    pub(super) number: u32,
    pub(super) team: String,
    pub(super) cef: Option<Version>,
}

/// Fetches a request: curl, or a stand-in in the tests.
pub(super) trait Get {
    /// Fetches what `config` (a curl configuration) asks into `into`, at most `limit` bytes in
    /// `seconds`, with the answer's headers in `headers`.
    ///
    /// # Errors
    ///
    /// Why not, in words for the person.
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        seconds: u32,
        into: &Path,
        headers: &Path,
    ) -> Result<(), String>;
}

/// `/usr/bin/curl`.
struct Curl;

impl Get for Curl {
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        seconds: u32,
        into: &Path,
        headers: &Path,
    ) -> Result<(), String> {
        crate::fetching::fetch_configured(config.expose(), limit, seconds, into, headers)
    }
}

/// Checks that an unpacked app is signed as a newer dist must be: the real checks, or a
/// stand-in in the tests.
pub(super) trait Verify {
    /// Checks `app` against this process's `team`, running programs in `work`, a new empty
    /// private directory.
    ///
    /// # Errors
    ///
    /// What is wrong, in words for the person.
    fn verify(&self, app: &Path, team: &str, work: &Path) -> Result<(), String>;
}

/// The real checks: B7b's of the bundle, with the team and notarization asked, then spctl.
pub(super) struct Signed;

impl Verify for Signed {
    fn verify(&self, app: &Path, team: &str, work: &Path) -> Result<(), String> {
        let developer_id = Signer::Certificate {
            sha1: [0; 20],
            developer_id: true,
        };
        sign::check_as(app, developer_id, work, &|path, identifier| {
            signature::check_notarized_by_team(path, team, identifier).map_err(|e| e.to_string())
        })?;
        let args = ["--assess", "--type", "execute", "-vv"]
            .map(std::ffi::OsString::from)
            .into_iter()
            .chain([app.as_os_str().to_owned()])
            .collect::<Vec<_>>();
        let (ended, said) = run_said(SPCTL, &args, work, MOST_TIME)?;
        // spctl names the identity, so only its source line is read.
        let notarized = String::from_utf8_lossy(&said)
            .lines()
            .any(|line| line == "source=Notarized Developer ID");
        match ended {
            Ended::Exited(0) if notarized => Ok(()),
            Ended::Exited(0) => {
                Err("Gatekeeper does not take it as a notarized Developer ID app".to_owned())
            }
            _ => Err("Gatekeeper refuses it".to_owned()),
        }
    }
}

/// Checks the private repository for a dist newer than the bundle `app`, this process's, with
/// `browser/` under the state directory, at `now`. Reads the keychain, which may ask the
/// person, and waits for the network for half an hour at most: never on the UI thread.
///
/// # Errors
///
/// Why the index could not be read, as an [`AppError`]; a newer dist that fails to fetch or
/// verify is said in [`AppReport::failed`].
pub fn check_app(browser: &Path, app: &Path, now: SystemTime) -> Result<AppReport, AppError> {
    let own = own(app)?;
    let item = keychain::generic_password(TOKEN_SERVICE)
        .map_err(|e| AppError::Keychain(e.to_string()))?
        .ok_or(AppError::NoToken)?;
    check_with(
        &Curl,
        &Signed,
        browser,
        &own,
        &item.account,
        &item.secret,
        now,
    )
}

/// The dist waiting in `browser` to be installed into the bundle `app`, this process's: one a
/// check verified, numbered above `app`'s and not rolled back from. It reads the disk only.
#[must_use]
pub fn waiting_app(browser: &Path, app: &Path) -> Option<AppBuild> {
    let own = own(app).ok()?;
    let dir = browser.join(DIR);
    let bad = read_bad(&dir);
    waiting_in(&dir).filter(|w| w.number > own.number && !bad.contains(&w.number))
}

/// Checks that the bundle at `path` is signed for this process's own team as oso, and
/// notarized: what a swap of a dist, in or back, asks of the copy (ADR 0212). It reads and
/// hashes the bundle: never on the UI thread.
///
/// # Errors
///
/// What is wrong, in words for the person.
pub(super) fn check_copy(path: &Path) -> Result<(), String> {
    let team = signature::own_team()
        .map_err(|e| e.to_string())?
        .ok_or("this oso is signed for no team")?;
    signature::check_notarized_by_team(path, &team, IDENTIFIER).map_err(|e| e.to_string())
}

/// Adds the dist numbered `number` to `browser/dist/bad`, so that it is never fetched or
/// installed again.
///
/// # Errors
///
/// If it could not be written, in words for the person.
pub(super) fn mark_bad(browser: &Path, number: u32) -> Result<(), String> {
    kept::mark_bad(&browser.join(DIR), number).map_err(|e| e.to_string())
}

/// The bundle `app`'s number as a dist (ADR 0212), its `CFBundleVersion`: `None` if it holds
/// no `distribution` mark or no such number.
#[must_use]
pub fn dist_number(app: &Path) -> Option<u32> {
    if !install::is_distribution(app) {
        return None;
    }
    let plist = read_plist(app).ok()?;
    plist_string(&plist, "CFBundleVersion").and_then(|n| number(&n))
}

/// What the bundle `app` is, if it is a dist that updates itself.
pub(super) fn own(app: &Path) -> Result<Own, AppError> {
    let number = dist_number(app).ok_or(AppError::NotADist)?;
    let team = signature::own_team()
        .ok()
        .flatten()
        .ok_or(AppError::NotADist)?;
    let cef = install::installed_version(app).and_then(|v| Version::parse(&v));
    Ok(Own { number, team, cef })
}

/// The check, with `get` fetching and `verify` checking signatures.
pub(super) fn check_with(
    get: &dyn Get,
    verify: &dyn Verify,
    browser: &Path,
    own: &Own,
    repository: &str,
    token: &Secret,
    now: SystemTime,
) -> Result<AppReport, AppError> {
    if !is_repository(repository) {
        return Err(AppError::Keychain(
            "its account is not a repository, as OWNER/NAME".to_owned(),
        ));
    }
    let token = std::str::from_utf8(token.expose())
        .ok()
        .filter(|t| is_token(t))
        .ok_or_else(|| AppError::Keychain("its password is not a token".to_owned()))?;
    let store = Store::open(browser).map_err(AppError::State)?;
    let _lock = store
        .lock()
        .map_err(AppError::State)?
        .ok_or(AppError::Busy)?;
    let dir = browser.join(DIR);
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(AppError::State(e)),
    }
    let work = store.work(now).map_err(AppError::State)?;
    let mut report = AppReport {
        own: own.number,
        ..AppReport::default()
    };

    let index = work.path().join("dists.txt");
    let headers = work.path().join("index-headers");
    let config = request(
        &format!("{API}/repos/{repository}/contents/dists.txt"),
        Some("application/vnd.github.raw"),
        Some(token),
    );
    let fetched = get.get(&config, index::LIMIT, SMALL_SECONDS, &index, &headers);
    let answer = read_headers(&headers);
    if let Err(why) = fetched {
        return Err(AppError::Index(match answer.status {
            Some(401 | 403) => {
                "GitHub refused the token: it may have expired, or lost access to the repository"
                    .to_owned()
            }
            Some(404) => {
                "GitHub has no dists.txt in the repository the keychain item names, or the token cannot read it".to_owned()
            }
            _ => why,
        }));
    }
    report.token_days = answer
        .expires
        .map(|day| day - days_since_epoch(now))
        .filter(|left| *left <= WARN_DAYS);
    let text = read_limited(&index, index::LIMIT).map_err(|e| AppError::Index(e.to_string()))?;
    let lines = index::parse(&text).map_err(AppError::Index)?;
    let newest = lines.last();
    report.newest = newest.map(AppBuild::from);
    let bad = read_bad(&dir);
    let wanted = newest.filter(|n| n.number > own.number && !bad.contains(&n.number));
    prune(&dir, wanted.map(|n| n.number));
    let Some(line) = wanted else {
        return Ok(report);
    };
    if let Some(waiting) = waiting_in(&dir).filter(|w| w.number == line.number) {
        report.waiting = Some(waiting);
        return Ok(report);
    }
    let run = || -> Result<(), String> {
        let app = fetch(get, work.path(), repository, token, line)?;
        check_app_bundle(verify, &app, own, &Expected::of(line), work.path())?;
        keep(&dir, &app, line)
    };
    match run() {
        Ok(()) => {
            report.waiting = Some(AppBuild::from(line));
            report.fetched = true;
        }
        Err(why) => report.failed = Some(format!("dist-{}: {why}", line.number)),
    }
    Ok(report)
}

/// Fetches `line`'s zip into `work`, checks it against the line, and unpacks it: the app.
fn fetch(
    get: &dyn Get,
    work: &Path,
    repository: &str,
    token: &str,
    line: &Line,
) -> Result<PathBuf, String> {
    let redirect = work.join("redirect");
    let headers = work.join("asset-headers");
    let config = request(
        &format!("{API}/repos/{repository}/releases/assets/{}", line.asset),
        Some("application/octet-stream"),
        Some(token),
    );
    get.get(&config, REDIRECT_LIMIT, SMALL_SECONDS, &redirect, &headers)?;
    let answer = read_headers(&headers);
    if answer.status != Some(302) {
        return Err("GitHub did not answer the asset with a redirect".to_owned());
    }
    let address = answer
        .location
        .as_deref()
        .filter(|a| is_assets_address(a))
        .ok_or_else(|| format!("GitHub redirected the asset somewhere other than {ASSETS}"))?;
    // The address is signed for this download and needs no token; none of the first request's
    // headers go with it.
    let zip = work.join("dist.zip");
    get.get(
        &request(address, None, None),
        line.size,
        ZIP_SECONDS,
        &zip,
        &work.join("zip-headers"),
    )?;
    let size = fs::symlink_metadata(&zip).map_err(|e| e.to_string())?.len();
    if size != line.size {
        return Err(format!(
            "the zip holds {size} bytes, not the index's {}",
            line.size
        ));
    }
    let sum =
        signature::file_sha256(&zip).map_err(|e| format!("the zip could not be read: {e}"))?;
    if hex(&sum) != line.sha256 {
        return Err("the zip's SHA-256 is not the index's".to_owned());
    }
    let unpacked = work.join("unpacked");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&unpacked)
        .map_err(|e| e.to_string())?;
    let args = tar_arguments(&zip, &unpacked, false, None);
    match run(TAR, &args, &unpacked, &unpacked, MOST_BYTES, MOST_TIME)? {
        Ended::Exited(0) => {}
        Ended::Exited(code) => {
            return Err(format!("tar could not unpack the zip safely (tar {code})"));
        }
        Ended::Signalled => return Err("tar was ended by a signal".to_owned()),
        Ended::TooLong => return Err("tar took too long".to_owned()),
        Ended::TooLarge => return Err("the app is too large".to_owned()),
    }
    let names: Vec<_> = fs::read_dir(&unpacked)
        .map_err(|e| e.to_string())?
        .map(|item| item.map(|i| i.file_name()))
        .collect::<Result<_, _>>()
        .map_err(|e| e.to_string())?;
    if names != ["oso.app"] {
        return Err("the zip holds something besides oso.app".to_owned());
    }
    let app = unpacked.join("oso.app");
    unpack::check_tree(&app, "the app")?;
    Ok(app)
}

/// What a dist must say it is: its index line's number, version and CEF.
pub(super) struct Expected<'a> {
    pub(super) number: u32,
    pub(super) version: &'a str,
    pub(super) cef: &'a Version,
}

impl<'a> Expected<'a> {
    fn of(line: &'a Line) -> Self {
        Self {
            number: line.number,
            version: &line.version,
            cef: &line.cef,
        }
    }
}

/// Checks the unpacked `app` against `own` and its index `line`.
pub(super) fn check_app_bundle(
    verify: &dyn Verify,
    app: &Path,
    own: &Own,
    line: &Expected<'_>,
    work: &Path,
) -> Result<(), String> {
    let plist = read_plist(app).map_err(|e| format!("its Info.plist could not be read: {e}"))?;
    let says = |key: &str| plist_string(&plist, key);
    if says("CFBundleIdentifier").as_deref() != Some(IDENTIFIER) {
        return Err("it is not oso".to_owned());
    }
    if says("CFBundleVersion").and_then(|n| number(&n)) != Some(line.number) {
        return Err("its build number is not the index's".to_owned());
    }
    if says("CFBundleShortVersionString").as_deref() != Some(line.version) {
        return Err("its version is not the index's".to_owned());
    }
    if !install::is_distribution(app) {
        return Err("it is not marked as a dist".to_owned());
    }
    let cef = install::installed_version(app).and_then(|v| Version::parse(&v));
    if cef.as_ref() != Some(line.cef) {
        return Err("its CEF is not the index's".to_owned());
    }
    if own.cef.as_ref().is_some_and(|own| line.cef < own) {
        return Err(format!(
            "its CEF {} is older than this oso's",
            line.cef.as_str()
        ));
    }
    let checks = work.join("checks");
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&checks)
        .map_err(|e| e.to_string())?;
    verify.verify(app, &own.team, &checks)
}

/// The headers curl wrote to `path`.
fn read_headers(path: &Path) -> Answer {
    let Ok(bytes) = read_limited(path, HEADERS_LIMIT) else {
        return Answer::default();
    };
    parse_headers(&String::from_utf8_lossy(&bytes))
}

#[cfg(test)]
mod stand_ins;
#[cfg(test)]
#[path = "whole_tests.rs"]
mod tests;
