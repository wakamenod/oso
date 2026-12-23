//! The tests of fetching the extensions' new versions, with a stand-in for the store.
//!
//! Must not depend on: the network, but in the one ignored test; the store is a stand-in.

use std::cell::RefCell;
use std::path::Path;
use std::time::SystemTime;

use super::{Fetched, Report, check_with};
use crate::extensions::crx::sha256;
use crate::extensions::store::Store;
use crate::extensions::testing::{KEYED, NEWER, PACKAGE, PUBLISHER, Scratch, TEST};
use crate::fetching::{Fetch, hex};

const PACKAGE_ADDRESS: &str = "https://clients2.googleusercontent.com/crx/blobs/AB-c_d/TEST.crx";

/// The store stand-in: offers `package` as `version`, and serves it; records what was asked.
struct Store_ {
    version: &'static str,
    package: Vec<u8>,
    asked: RefCell<Vec<String>>,
}

impl Store_ {
    fn new(version: &'static str, package: &[u8]) -> Self {
        Self {
            version,
            package: package.to_vec(),
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl Fetch for Store_ {
    fn fetch(
        &self,
        address: &str,
        limit: u64,
        _: u32,
        into: &Path,
        _: &dyn Fn(u64),
    ) -> Result<(), String> {
        self.asked.borrow_mut().push(address.to_owned());
        let bytes = if address == PACKAGE_ADDRESS {
            self.package.clone()
        } else {
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?><gupdate protocol="2.0"><app appid="{}" status="ok"><updatecheck codebase="{PACKAGE_ADDRESS}" hash_sha256="{}" size="{}" status="ok" version="{}"/></app></gupdate>"#,
                TEST.id,
                hex(&sha256(&self.package)),
                self.package.len(),
                self.version,
            )
            .into_bytes()
        };
        if bytes.len() as u64 > limit {
            return Err("too large".into());
        }
        std::fs::write(into, bytes).map_err(|e| e.to_string())
    }
}

fn checked(fetcher: &Store_, browser: &Path) -> Report {
    check_with(
        fetcher,
        browser,
        "158.0.8127.89",
        &[&TEST],
        &[PUBLISHER],
        SystemTime::now(),
    )
    .unwrap()
}

fn kept(browser: &Path) -> Vec<String> {
    let store = Store::open(browser).unwrap();
    (store.versions(&TEST).unwrap().iter())
        .map(ToString::to_string)
        .collect()
}

#[test]
fn a_new_version_is_fetched_verified_and_kept_once() {
    let browser = Scratch::new("extcheck");
    let fetcher = Store_::new("1.2.3", PACKAGE);
    let first = checked(&fetcher, browser.path());
    assert_eq!(
        first,
        Report {
            fetched: vec![Fetched {
                title: "Test",
                version: "1.2.3".into(),
                added_permissions: Some(vec![]),
            }],
            failed: vec![],
            withdrawn: vec![],
        }
    );
    assert_eq!(kept(browser.path()), ["1.2.3"]);
    assert_eq!(
        fetcher.asked.borrow()[0],
        format!(
            "https://clients2.google.com/service/update2/crx?prodversion=158.0.8127.89&acceptformat=crx3&x=id%3D{}%26uc",
            TEST.id
        )
    );
    // Asked again, nothing is new, and the package is not fetched.
    let again = checked(&fetcher, browser.path());
    assert_eq!(again, Report::default());
    assert_eq!(fetcher.asked.borrow().len(), 3);
}

#[test]
fn a_newer_version_tells_the_permissions_it_adds_and_an_older_is_never_taken() {
    let browser = Scratch::new("extcheck");
    checked(&Store_::new("1.2.3", PACKAGE), browser.path());
    let newer = checked(&Store_::new("1.2.4", NEWER), browser.path());
    assert_eq!(newer.fetched[0].version, "1.2.4");
    assert_eq!(
        newer.fetched[0].added_permissions.as_deref(),
        Some(&["tabs".to_owned()][..])
    );
    let older = Store_::new("1.2.3", PACKAGE);
    assert_eq!(checked(&older, browser.path()), Report::default());
    assert_eq!(kept(browser.path()), ["1.2.4", "1.2.3"]);
}

#[test]
fn a_package_that_fails_is_not_kept_and_says_why() {
    let browser = Scratch::new("extcheck");
    // The store offers 1.2.4, but the package says 1.2.3.
    let other = checked(&Store_::new("1.2.4", PACKAGE), browser.path());
    assert_eq!(
        other.failed,
        ["Test: its manifest gives another version than the store"]
    );
    // A changed package, whose answer gives its own SHA-256.
    let mut changed = PACKAGE.to_vec();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    let refused = checked(&Store_::new("1.2.3", &changed), browser.path());
    assert_eq!(
        refused.failed,
        ["Test: its package was refused: a proof's signature does not verify"]
    );
    // A package whose manifest names a key of its own.
    let keyed = checked(&Store_::new("1.2.5", KEYED), browser.path());
    assert_eq!(keyed.failed, ["Test: its manifest names a key of its own"]);
    assert!(kept(browser.path()).is_empty());
}

/// A store that no longer has the extension.
struct Withdrawn;

impl Fetch for Withdrawn {
    fn fetch(&self, _: &str, _: u64, _: u32, into: &Path, _: &dyn Fn(u64)) -> Result<(), String> {
        let answer = format!(
            r#"<?xml version="1.0"?><gupdate protocol="2.0"><app appid="{}" status="error-unknownApplication"></app></gupdate>"#,
            TEST.id
        );
        std::fs::write(into, answer).map_err(|e| e.to_string())
    }
}

#[test]
fn an_extension_the_store_withdrew_is_marked_until_offered_again() {
    let browser = Scratch::new("extcheck");
    checked(&Store_::new("1.2.3", PACKAGE), browser.path());
    let withdrawn = check_with(
        &Withdrawn,
        browser.path(),
        "158.0.8127.89",
        &[&TEST],
        &[PUBLISHER],
        SystemTime::now(),
    )
    .unwrap();
    assert_eq!(withdrawn.withdrawn, ["Test"]);
    let store = Store::open(browser.path()).unwrap();
    assert!(store.withdrawn(&TEST));
    let prepared =
        crate::extensions::prepare::prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert!(prepared.loaded.is_empty());
    assert_eq!(
        prepared.said,
        ["Test is not loaded: the Chrome Web Store no longer has it"]
    );
    drop(prepared);
    checked(&Store_::new("1.2.3", PACKAGE), browser.path());
    assert!(!store.withdrawn(&TEST));
}

#[test]
#[ignore = "reaches the Chrome Web Store: OSO_EXT_BROWSER names a scratch browser/ directory, OSO_EXT_NAME the extension"]
fn a_real_check_fetches_from_the_store() {
    let browser = std::env::var_os("OSO_EXT_BROWSER").expect("OSO_EXT_BROWSER");
    let name = std::env::var("OSO_EXT_NAME").unwrap_or_else(|_| "ublock-origin-lite".into());
    let extension = (crate::extensions::EXTENSIONS.iter())
        .find(|extension| extension.name == name)
        .expect("an extension oso pins");
    let found = check_with(
        &crate::fetching::Curl,
        Path::new(&browser),
        "158.0.8127.89",
        &[extension],
        &[crate::extensions::PUBLISHER],
        SystemTime::now(),
    )
    .unwrap();
    assert!(found.failed.is_empty(), "{found:?}");
}
