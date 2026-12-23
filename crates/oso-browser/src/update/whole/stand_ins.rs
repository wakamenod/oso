//! Stand-ins for the tests of a dist's check and staging (ADR 0212): a stand-in `oso.app`
//! zipped with `/usr/bin/tar` in a new scratch directory, GitHub's answers, and signature checks
//! that pass or fail as told, as a stand-in app has no signature.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::cell::RefCell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use oso_platform::keychain::Secret;

use super::{AppBuild, Own, Verify, check_with};
use crate::fetching::{Ended, TAR, hex, run};
use crate::update::list::Version;
use crate::update::repository::Get;
use crate::update::sign;

pub(super) const CEF: &str = "146.0.6+gabcdef0+chromium-146.0.7680.65";
pub(super) const OLDER_CEF: &str = "145.0.1+gabcdef0+chromium-145.0.7600.1";
pub(super) const REPO: &str = "owner/dists";
pub(super) const TOKEN: &str = "github_pat_example_0123";
pub(super) const LOCATION: &str =
    "https://release-assets.githubusercontent.com/github-production-release-asset/1?sig=abc&exp=1";

/// 2026-12-02, noon UTC.
pub(super) fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(20_789 * 86_400 + 43_200)
}

pub(super) fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "oso-whole-{name}-{}-{}",
        std::process::id(),
        crate::fetching::random_name().unwrap()
    ));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stand-in `oso.app` for dist `number`, zipped into `dir`: its zip's path, size and SHA-256.
pub(super) fn zipped(dir: &Path, number: &str, version: &str, cef: &str) -> (PathBuf, u64, String) {
    let made = dir.join("made");
    let app = made.join("oso.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    fs::write(app.join("Contents/MacOS/oso"), b"#!/bin/sh\n").unwrap();
    // Every oso.app holds the view helper beside oso (ADR 0231).
    fs::write(app.join(sign::VIEW_HELPER), b"#!/bin/sh\n").unwrap();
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

pub(super) fn index_line(number: u32, size: u64, sha: &str) -> String {
    format!("dist {number} 0.1.0 {CEF} {size} {sha} 555 2026-12-02")
}

/// GitHub as the check sees it: what each address answers.
pub(super) struct Server {
    index: Vec<u8>,
    pub(super) index_headers: String,
    pub(super) asset_headers: String,
    zip: PathBuf,
    /// Each address asked, and whether the token went with it.
    pub(super) asked: RefCell<Vec<(String, bool)>>,
}

impl Server {
    pub(super) fn new(index: &str, zip: PathBuf) -> Self {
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
        grew: &dyn Fn(u64),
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
            // As curl's file is seen to grow: half of it, then all.
            grew(bytes.len() as u64 / 2);
            grew(bytes.len() as u64);
            fs::write(into, bytes).unwrap();
        } else {
            return Err(format!("no such address {address}"));
        }
        Ok(())
    }
}

/// Signatures as the stand-in app has none: this says what the real check would.
pub(super) struct Passes(pub(super) bool);

impl Verify for Passes {
    fn verify(&self, app: &Path, team: &str, work: &Path) -> Result<(), String> {
        assert_eq!(team, "ABCDE12345");
        assert!(app.join("Contents/Info.plist").is_file());
        assert!(
            app.join(sign::VIEW_HELPER).is_file(),
            "the view helper unpacked"
        );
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

    fn assess(&self, _: &Path, _: &Path) -> Result<(), String> {
        assert!(self.0, "Gatekeeper is asked last");
        Ok(())
    }
}

pub(super) fn own(number: u32) -> Own {
    Own {
        number,
        team: "ABCDE12345".to_owned(),
        cef: Version::parse(OLDER_CEF),
    }
}

pub(super) fn token() -> Secret {
    Secret::from(TOKEN.as_bytes().to_vec())
}

pub(super) fn build(number: u32, sha: &str) -> AppBuild {
    AppBuild {
        number,
        version: "0.1.0".to_owned(),
        cef: CEF.to_owned(),
        sha256: sha.to_owned(),
    }
}

/// A dist fetched and waiting in `browser`, and a running `oso.app` in `dir/apps`, numbered 5.
pub(super) fn waiting_and_running(dir: &Path, browser: &Path) -> (PathBuf, String) {
    let (zip, size, sha) = zipped(dir, "8", "0.1.0", CEF);
    let index = format!("oso-dists 1\n{}\n", index_line(8, size, &sha));
    let server = Server::new(&index, zip);
    let report = check_with(
        &server,
        &Passes(true),
        browser,
        &own(5),
        REPO,
        &token(),
        now(),
    )
    .unwrap();
    assert!(report.fetched);
    let app = dir.join("apps/oso.app");
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::write(app.join("Contents/MacOS/oso"), b"#!/bin/sh\n").unwrap();
    (app, sha)
}
