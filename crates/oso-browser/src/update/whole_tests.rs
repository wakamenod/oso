//! The tests of a dist looking for a newer dist, on a stand-in `oso.app` zipped here with
//! `/usr/bin/tar`, in a new scratch directory: a stand-in answers for GitHub, and another for
//! the signature checks, which a stand-in app cannot pass. Nothing is fetched, and no keychain
//! is read.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_platform::keychain::Secret;

use super::answer::day_of;
use super::{
    AppBuild, AppError, Get, Own, Verify, check_with, is_assets_address, is_repository,
    parse_headers, plist_string,
};
use crate::fetching::{Ended, TAR, hex, run};
use crate::update::list::Version;

const CEF: &str = "146.0.6+gabcdef0+chromium-146.0.7680.65";
const OLDER_CEF: &str = "145.0.1+gabcdef0+chromium-145.0.7600.1";
const REPO: &str = "owner/dists";
const TOKEN: &str = "github_pat_example_0123";
const LOCATION: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=abc&exp=1";

/// 2026-12-02, noon UTC.
fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(20_789 * 86_400 + 43_200)
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oso-whole-{name}-{}-{}",
        std::process::id(),
        crate::fetching::random_name().unwrap()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stand-in `oso.app` for dist `number`, zipped into `dir`: its zip's path, size and SHA-256.
fn zipped(dir: &Path, number: &str, version: &str, cef: &str) -> (PathBuf, u64, String) {
    let made = dir.join("made");
    let app = made.join("oso.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(app.join("Contents/MacOS/oso"), b"#!/bin/sh\n").unwrap();
    fs::write(
        app.join("Contents/Info.plist"),
        format!(
            "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>CFBundleIdentifier</key>\n\t<string>io.github.wakamenod.oso</string>\n\t<key>CFBundleShortVersionString</key>\n\t<string>{version}</string>\n\t<key>CFBundleVersion</key>\n\t<string>{number}</string>\n</dict>\n</plist>\n"
        ),
    )
    .unwrap();
    fs::write(app.join("Contents/Resources/distribution"), "1\n").unwrap();
    fs::write(
        app.join("Contents/Resources/cef-version"),
        format!("{cef}\n"),
    )
    .unwrap();
    let zip = dir.join("dist.zip");
    let args: Vec<OsString> = ["-c", "--format", "zip", "-f"]
        .map(OsString::from)
        .into_iter()
        .chain([
            zip.clone().into(),
            "-C".into(),
            made.clone().into(),
            "oso.app".into(),
        ])
        .collect();
    let ended = run(TAR, &args, dir, dir, 1 << 30, Duration::from_secs(60)).unwrap();
    assert_eq!(ended, Ended::Exited(0));
    fs::remove_dir_all(&made).unwrap();
    let size = fs::metadata(&zip).unwrap().len();
    let sum = hex(&oso_platform::signature::file_sha256(&zip).unwrap());
    (zip, size, sum)
}

fn index_line(number: u32, size: u64, sha: &str) -> String {
    format!("dist {number} 0.1.0 {CEF} {size} {sha} 555 2026-12-02")
}

/// GitHub as the check sees it: what each address answers.
struct Server {
    index: Vec<u8>,
    index_headers: String,
    asset_headers: String,
    zip: PathBuf,
    /// Each address asked, and whether the token went with it.
    asked: RefCell<Vec<(String, bool)>>,
}

impl Server {
    fn new(index: &str, zip: PathBuf) -> Self {
        Self {
            index: index.as_bytes().to_vec(),
            index_headers: "HTTP/2 200\r\ncontent-type: text/plain\r\n\r\n".to_owned(),
            asset_headers: format!("HTTP/2 302\r\nLocation: {LOCATION}\r\n\r\n"),
            zip,
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl Get for Server {
    fn get(
        &self,
        config: &Secret,
        limit: u64,
        _seconds: u32,
        into: &Path,
        headers: &Path,
    ) -> Result<(), String> {
        let config = std::str::from_utf8(config.expose()).unwrap();
        let address = config
            .lines()
            .find_map(|l| l.strip_prefix("url = \"")?.strip_suffix('"'))
            .unwrap()
            .to_owned();
        let token = config.contains(&format!("Authorization: Bearer {TOKEN}"));
        self.asked.borrow_mut().push((address.clone(), token));
        if address == format!("https://api.github.com/repos/{REPO}/contents/dists.txt") {
            fs::write(headers, &self.index_headers).unwrap();
            if !self.index_headers.starts_with("HTTP/2 200") {
                return Err("the server answered with an error (curl 22)".to_owned());
            }
            fs::write(into, &self.index).unwrap();
        } else if address == format!("https://api.github.com/repos/{REPO}/releases/assets/555") {
            fs::write(headers, &self.asset_headers).unwrap();
            fs::write(into, b"").unwrap();
        } else if address == LOCATION {
            fs::write(headers, "HTTP/2 200\r\n\r\n").unwrap();
            let bytes = fs::read(&self.zip).unwrap();
            if bytes.len() as u64 > limit {
                return Err("it was larger than expected".to_owned());
            }
            fs::write(into, bytes).unwrap();
        } else {
            return Err(format!("no such address {address}"));
        }
        Ok(())
    }
}

/// Signatures as the stand-in app has none: this says what the real check would.
struct Passes(bool);

impl Verify for Passes {
    fn verify(&self, app: &Path, team: &str, work: &Path) -> Result<(), String> {
        assert_eq!(team, "ABCDE12345");
        assert!(app.join("Contents/Info.plist").is_file());
        assert!(
            fs::read_dir(work).unwrap().next().is_none(),
            "an empty place to run"
        );
        if self.0 {
            Ok(())
        } else {
            Err("it is not notarized".to_owned())
        }
    }
}

fn own(number: u32) -> Own {
    Own {
        number,
        team: "ABCDE12345".to_owned(),
        cef: Version::parse(OLDER_CEF),
    }
}

fn token() -> Secret {
    Secret::from(TOKEN.as_bytes().to_vec())
}

fn build(number: u32, sha: &str) -> AppBuild {
    AppBuild {
        number,
        version: "0.1.0".to_owned(),
        cef: CEF.to_owned(),
        sha256: sha.to_owned(),
    }
}

#[test]
fn a_newer_dist_is_fetched_verified_and_kept_waiting_once() {
    let dir = scratch("newer");
    let browser = dir.join("browser");
    let (zip, size, sha) = zipped(&dir, "8", "0.1.0", CEF);
    let index = format!(
        "oso-dists 1\n{}\n{}\n",
        index_line(5, size, &sha),
        index_line(8, size, &sha)
    );
    let server = Server::new(&index, zip);
    let report = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(report.own, 5);
    assert_eq!(report.newest, Some(build(8, &sha)));
    assert_eq!(report.waiting, Some(build(8, &sha)));
    assert!(report.fetched);
    assert_eq!(report.failed, None);
    assert!(browser.join("dist/8/oso.app/Contents/Info.plist").is_file());
    // The token went to GitHub's API alone, and the zip came from the redirect's address.
    let asked = server.asked.borrow().clone();
    assert_eq!(
        asked,
        [
            (
                format!("https://api.github.com/repos/{REPO}/contents/dists.txt"),
                true
            ),
            (
                format!("https://api.github.com/repos/{REPO}/releases/assets/555"),
                true
            ),
            (LOCATION.to_owned(), false),
        ]
    );
    // The next check finds it waiting, and fetches only the index.
    server.asked.borrow_mut().clear();
    let again = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(again.waiting, Some(build(8, &sha)));
    assert!(!again.fetched);
    assert_eq!(server.asked.borrow().len(), 1);
    // Once this oso is dist-8 itself, nothing waits and the copy goes.
    let installed = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(8),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(installed.waiting, None);
    assert!(!browser.join("dist/8").exists());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn nothing_is_fetched_for_a_dist_not_newer_or_rolled_back() {
    let dir = scratch("older");
    let browser = dir.join("browser");
    let (zip, size, sha) = zipped(&dir, "8", "0.1.0", CEF);
    let index = format!("oso-dists 1\n{}\n", index_line(8, size, &sha));
    let server = Server::new(&index, zip);
    let report = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(9),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(report.newest, Some(build(8, &sha)));
    assert_eq!(report.waiting, None);
    fs::write(browser.join("dist/bad"), "8\n").unwrap();
    let report = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(report.waiting, None);
    assert_eq!(report.failed, None);
    assert_eq!(server.asked.borrow().len(), 2, "only the index, twice");
    let empty = Server::new("oso-dists 1\n", PathBuf::new());
    let report = check_with(
        &empty,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(report.newest, None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_dist_that_does_not_check_out_is_not_kept() {
    let dir = scratch("refused");
    let browser = dir.join("browser");
    let failed = |server: &Server, verify: &Passes| {
        let report = check_with(server, verify, &browser, &own(5), REPO, &token(), now()).unwrap();
        assert_eq!(report.waiting, None);
        assert!(!browser.join("dist/8").exists());
        report.failed.unwrap()
    };
    let (zip, size, sha) = zipped(&dir, "8", "0.1.0", CEF);
    let line = |size: u64, sha: &str| format!("oso-dists 1\n{}\n", index_line(8, size, sha));

    // Not signed and notarized as it must be.
    let server = Server::new(&line(size, &sha), zip.clone());
    assert_eq!(
        failed(&server, &Passes(false)),
        "dist-8: it is not notarized"
    );
    // Another SHA-256, another size.
    let server = Server::new(&line(size, &"b".repeat(64)), zip.clone());
    assert_eq!(
        failed(&server, &Passes(true)),
        "dist-8: the zip's SHA-256 is not the index's"
    );
    let server = Server::new(&line(size - 1, &sha), zip.clone());
    assert!(failed(&server, &Passes(true)).contains("larger than expected"));
    // A redirect to another host, or none.
    let mut server = Server::new(&line(size, &sha), zip.clone());
    server.asset_headers = "HTTP/2 302\r\nlocation: https://example.com/x\r\n\r\n".to_owned();
    assert_eq!(
        failed(&server, &Passes(true)),
        "dist-8: GitHub redirected the asset somewhere other than release-assets.githubusercontent.com"
    );
    server.asset_headers = "HTTP/2 200\r\n\r\n".to_owned();
    assert_eq!(
        failed(&server, &Passes(true)),
        "dist-8: GitHub did not answer the asset with a redirect"
    );
    // An app whose number, version or CEF is not the line's.
    let (zip, size, sha) = zipped(&scratch("other-number"), "9", "0.1.0", CEF);
    let server = Server::new(&line(size, &sha), zip);
    assert_eq!(
        failed(&server, &Passes(true)),
        "dist-8: its build number is not the index's"
    );
    let (zip, size, sha) = zipped(&scratch("other-version"), "8", "0.2.0", CEF);
    let server = Server::new(&line(size, &sha), zip);
    assert_eq!(
        failed(&server, &Passes(true)),
        "dist-8: its version is not the index's"
    );
    let (zip, size, sha) = zipped(&scratch("other-cef"), "8", "0.1.0", OLDER_CEF);
    let server = Server::new(&line(size, &sha), zip);
    assert_eq!(
        failed(&server, &Passes(true)),
        "dist-8: its CEF is not the index's"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_refused_token_and_its_expiry_are_said() {
    let dir = scratch("token");
    let browser = dir.join("browser");
    let mut server = Server::new("oso-dists 1\n", PathBuf::new());
    server.index_headers =
        "HTTP/2 200\r\ngithub-authentication-token-expiration: 2026-12-12 08:00:00 UTC\r\n\r\n"
            .to_owned();
    let report = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(report.token_days, Some(10));
    server.index_headers =
        "HTTP/2 200\r\ngithub-authentication-token-expiration: 2027-06-01 08:00:00 UTC\r\n\r\n"
            .to_owned();
    let report = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert_eq!(report.token_days, None);
    server.index_headers = "HTTP/2 401\r\n\r\n".to_owned();
    let refused = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        REPO,
        &token(),
        now(),
    );
    assert!(
        matches!(&refused, Err(AppError::Index(why)) if why.starts_with("GitHub refused the token")),
        "{refused:?}"
    );
    // A token or repository of another form never reaches a request.
    let odd = Secret::from(b"ghp_\"x".to_vec());
    let refused = check_with(&server, &Passes(true), &browser, &own(5), REPO, &odd, now());
    assert!(matches!(refused, Err(AppError::Keychain(_))));
    let refused = check_with(
        &server,
        &Passes(true),
        &browser,
        &own(5),
        "a/b/c",
        &token(),
        now(),
    );
    assert!(matches!(refused, Err(AppError::Keychain(_))));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn only_an_https_address_of_the_assets_host_is_followed() {
    assert!(is_assets_address(LOCATION));
    for refused in [
        "http://release-assets.githubusercontent.com/x",
        "https://release-assets.githubusercontent.com.example.com/x",
        "https://release-assets.githubusercontent.com:8443/x",
        "https://user@release-assets.githubusercontent.com/x",
        "https://evil.example/release-assets.githubusercontent.com/x",
        "https://release-assets.githubusercontent.com",
        "https://release-assets.githubusercontent.com/x\"y",
        "https://release-assets.githubusercontent.com/x y",
        "https://release-assets.githubusercontent.com/x\\y",
    ] {
        assert!(!is_assets_address(refused), "{refused}");
    }
    let long = format!(
        "https://release-assets.githubusercontent.com/{}",
        "a".repeat(4096)
    );
    assert!(!is_assets_address(&long));
}

#[test]
fn headers_dates_and_plists_are_read_strictly() {
    let answer = parse_headers(
        "HTTP/1.1 302 Found\r\nLocation: https://x/\r\nGitHub-Authentication-Token-Expiration: 2027-01-01 00:00:00 UTC\r\n\r\n",
    );
    assert_eq!(answer.status, Some(302));
    assert_eq!(answer.location.as_deref(), Some("https://x/"));
    assert_eq!(answer.expires, day_of("2027-01-01"));
    assert_eq!(day_of("1970-01-01"), Some(0));
    assert_eq!(day_of("2026-12-02"), Some(20_789));
    assert_eq!(day_of("2026-13-02"), None);
    assert_eq!(day_of("2026/12/02"), None);
    assert!(is_repository("owner/dists"));
    assert!(is_repository("o-w/d.i_s"));
    for odd in [
        "owner",
        "/dists",
        "owner/",
        "a/b/c",
        "o w/d",
        "owner/..",
        "own\"er/d",
    ] {
        assert!(!is_repository(odd), "{odd}");
    }
    let plist = "<key>CFBundleVersion</key>\n\t<string>8</string>\n<key>Other</key><string>a&amp;b</string>";
    assert_eq!(plist_string(plist, "CFBundleVersion").as_deref(), Some("8"));
    assert_eq!(plist_string(plist, "Other"), None);
    assert_eq!(plist_string(plist, "Missing"), None);
    let twice = format!("{plist}{plist}");
    assert_eq!(plist_string(&twice, "CFBundleVersion"), None);
}

#[test]
fn the_real_checks_refuse_an_app_with_no_signature() {
    use super::Signed;
    let dir = scratch("signed");
    let app = dir.join("oso.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/MacOS/oso"), b"#!/bin/sh\n").unwrap();
    let work = dir.join("work");
    fs::create_dir(&work).unwrap();
    assert!(Signed.verify(&app, "ABCDE12345", &work).is_err());
    fs::remove_dir_all(&dir).unwrap();
}
