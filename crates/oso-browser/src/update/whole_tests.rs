//! The tests of a dist looking for a newer dist, on a stand-in `oso.app` zipped here with
//! `/usr/bin/tar`, in a new scratch directory: a stand-in answers for GitHub, and another for
//! the signature checks, which a stand-in app cannot pass. Nothing is fetched, and no keychain
//! is read.
//!
//! Must not depend on: the network, the person's keychain or their `oso.app`.

use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

use oso_platform::keychain::{Item, Secret};

use super::stand_ins::{
    CEF, LOCATION, OLDER_CEF, Passes, REPO, Server, build, index_line, now, own, scratch, token,
    zipped,
};
use super::{AppError, Verify, check_telling, check_with, dist_number, plist_string};
use crate::update::progress::{Build, Progress};
use crate::update::repository::{day_of, is_assets_address, is_repository, parse_headers};

#[test]
fn a_dist_number_is_its_bundle_version_with_the_distribution_mark() {
    let dir = scratch("number");
    let app = dir.join("oso.app");
    fs::create_dir_all(app.join("Contents/Resources")).unwrap();
    let plist = |number: &str| {
        let text = format!(
            "<?xml version=\"1.0\"?>\n<plist version=\"1.0\">\n<dict>\n\t<key>CFBundleShortVersionString</key>\n\t<string>0.1.0</string>\n\t<key>CFBundleVersion</key>\n\t<string>{number}</string>\n</dict>\n</plist>\n"
        );
        fs::write(app.join("Contents/Info.plist"), text).unwrap();
    };
    plist("3");
    assert_eq!(dist_number(&app), None, "no distribution mark: no dist");
    fs::write(app.join("Contents/Resources/distribution"), "1\n").unwrap();
    assert_eq!(dist_number(&app), Some(3));
    for not_a_number in ["0.1.0", "03", "", "x"] {
        plist(not_a_number);
        assert_eq!(dist_number(&app), None, "{not_a_number:?}");
    }
    fs::remove_file(app.join("Contents/Info.plist")).unwrap();
    assert_eq!(dist_number(&app), None, "no Info.plist");
    fs::remove_dir_all(&dir).unwrap();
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
fn a_dist_to_fetch_is_told_once_after_the_index_and_before_its_download() {
    let dir = scratch("told");
    let browser = dir.join("browser");
    let (zip, size, sha) = zipped(&dir, "8", "0.1.0", CEF);
    let index = format!("oso-dists 1\n{}\n", index_line(8, size, &sha));
    let server = Server::new(&index, zip);
    let item = Item {
        account: REPO.to_owned(),
        secret: token(),
    };
    // How far it was told to be, and how many addresses were asked by then.
    let told = RefCell::new(Vec::new());
    let check = |verify: &Passes, number: u32| {
        server.asked.borrow_mut().clear();
        let tell = |progress: Progress| {
            let asked = server.asked.borrow().len();
            told.borrow_mut().push((progress, asked));
        };
        check_telling(&server, verify, &browser, &own(number), &item, now(), &tell).unwrap()
    };
    let come = |received| Progress::Downloading {
        build: Build::Dist(8),
        received,
        size,
    };
    let checks = |step| Progress::Verifying {
        build: Build::Dist(8),
        step,
        of: 4,
    };
    // Told before the download that none is here, then its bytes, then each check.
    let all = [
        (come(0), 1),
        (come(size / 2), 3),
        (come(size), 3),
        (checks(1), 3),
        (checks(2), 3),
        (checks(3), 3),
        (checks(4), 3),
    ];
    // Not newer: nothing to tell.
    assert_eq!(check(&Passes(true), 8).waiting, None);
    assert!(told.take().is_empty());
    // Also of one that is then refused, up to the check that refuses it.
    assert!(check(&Passes(false), 5).failed.is_some());
    assert_eq!(told.take(), all[..6]);
    assert!(check(&Passes(true), 5).fetched);
    assert_eq!(told.take(), all);
    // It already waits: nothing is downloaded, nor told.
    assert!(!check(&Passes(true), 5).fetched);
    assert!(told.take().is_empty());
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
