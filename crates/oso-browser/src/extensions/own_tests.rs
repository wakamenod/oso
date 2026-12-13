//! The tests of the person's own extensions (ADR 0311): what `config.toml` may name, the
//! package's file and the way to it, its proof by the developer key alone, and how it is
//! unpacked for a start of CEF.
//!
//! Must not depend on: the network or the person's state directory; the packages are the tests'
//! own, made by `testdata/make.py` with a key that is not kept.

use std::fs;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Own, open, verify_own};
use crate::extensions::crx::{Publishers, id_of, sha256, verify_reading};
use crate::extensions::testing::{KEYED, OWN, OWN_ID, OWN_KEYED, PUBLISHER, Scratch, TEST};
use crate::extensions::{EXTENSIONS, Source, prepare};

/// `bytes` written as `name` in `dir`, mode `0600`.
fn package(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    path
}

/// The bytes base64 `text` holds.
fn unbase64(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let digits: Vec<u8> = text.bytes().filter(|&c| c != b'=').map(value).collect();
    let mut out = Vec::new();
    for chunk in digits.chunks(4) {
        let n =
            (chunk.iter().enumerate()).fold(0_u32, |n, (i, &d)| n | u32::from(d) << (18 - 6 * i));
        out.extend_from_slice(&n.to_be_bytes()[1..chunk.len()]);
    }
    out
}

#[test]
fn config_names_a_plain_name_an_id_and_an_absolute_path() {
    let path = Path::new("/a/b.crx");
    let own = Own::new("my-tool-2", OWN_ID, path).unwrap();
    assert_eq!(
        (own.name(), own.id(), own.package()),
        ("my-tool-2", OWN_ID, path)
    );
    assert_eq!(own.dir_name(), format!("own-{OWN_ID}"));
    for name in ["", "my tool", "tool/..", "é", &"a".repeat(33)] {
        assert!(Own::new(name, OWN_ID, path).is_err(), "{name:?}");
    }
    for id in ["", "abc", &"q".repeat(32), &"A".repeat(32), &"a".repeat(33)] {
        assert!(Own::new("t", id, path).is_err(), "{id:?}");
    }
    for pinned in EXTENSIONS {
        let why = Own::new(pinned.name, OWN_ID, path).unwrap_err();
        assert!(why.contains("an extension oso pins"), "{why}");
        let why = Own::new("t", pinned.id, path).unwrap_err();
        assert!(why.contains("an extension oso pins"), "{why}");
    }
    let long = PathBuf::from(format!("/{}", "a".repeat(1024)));
    for package in [Path::new("b.crx"), Path::new("~/b.crx"), &long] {
        assert!(Own::new("t", OWN_ID, package).is_err(), "{package:?}");
    }
    let nul = std::ffi::OsStr::from_bytes(b"/a\0b.crx");
    assert!(Own::new("t", OWN_ID, Path::new(nul)).is_err());
}

#[test]
fn an_own_package_needs_its_developer_proof_alone_and_a_pinned_one_still_the_store() {
    let scratch = Scratch::new("own");
    let path = package(scratch.path(), "own.crx", OWN);
    let verified = verify_reading(open(&path).unwrap(), OWN_ID, Publishers::Own, None).unwrap();
    assert_eq!(id_of(&sha256(&verified.developer_key)[..16]), OWN_ID);
    assert_eq!(verified.sha256, sha256(OWN));
    // As a pinned extension, it has no store's proof.
    let reading = open(&path).unwrap();
    let why = verify_reading(reading, OWN_ID, Publishers::OneOf(&[PUBLISHER]), None).unwrap_err();
    assert_eq!(why, "it has no proof by the Chrome Web Store");
    let why =
        verify_reading(open(&path).unwrap(), OWN_ID, Publishers::OneOf(&[]), None).unwrap_err();
    assert_eq!(why, "it has no proof by the Chrome Web Store");
    // Named by another ID, the message names the one its key gives, to copy once checked.
    let why = verify_reading(open(&path).unwrap(), TEST.id, Publishers::Own, None).unwrap_err();
    assert_eq!(
        why,
        format!(
            "the package is signed by the key of ID {OWN_ID}, not {} as config.toml says",
            TEST.id
        )
    );
    // A byte changed anywhere is refused, with no store's proof to need.
    let mut changed = OWN.to_vec();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    let changed = package(scratch.path(), "changed.crx", &changed);
    let why = verify_reading(open(&changed).unwrap(), OWN_ID, Publishers::Own, None).unwrap_err();
    assert_eq!(why, "a proof's signature does not verify");
    assert!(verify_own(&Own::new("t", OWN_ID, &path).unwrap()).is_ok());
    let why = verify_own(&Own::new("t", OWN_ID, &changed).unwrap()).unwrap_err();
    assert_eq!(why, "a proof's signature does not verify");
}

#[test]
fn a_package_others_can_change_or_reach_through_a_link_is_refused() {
    let scratch = Scratch::new("own");
    let path = package(scratch.path(), "own.crx", OWN);
    assert!(open(&path).is_ok());
    let link = scratch.path().join("link.crx");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert_eq!(open(&link).unwrap_err(), "its path ends in a link");
    assert_eq!(open(scratch.path()).unwrap_err(), "its path names no file");
    assert!(open(&scratch.path().join("none.crx")).is_err());
    for mode in [0o620, 0o602] {
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(
            open(&path).unwrap_err(),
            "another user can change the package",
            "{mode:o}"
        );
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    let way = scratch.path().join("way");
    fs::create_dir(&way).unwrap();
    let inside = package(&way, "own.crx", OWN);
    fs::set_permissions(&way, fs::Permissions::from_mode(0o770)).unwrap();
    assert_eq!(
        open(&inside).unwrap_err(),
        "another user can change a directory on the way to the package"
    );
    fs::set_permissions(&way, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(open(&inside).is_ok());
}

#[test]
fn an_own_extension_is_unpacked_afresh_confined_with_no_native_messaging() {
    let browser = Scratch::new("ownprepare");
    let packages = Scratch::new("ownpackages");
    let path = package(packages.path(), "own.crx", OWN);
    let own = Own::new("my-tool", OWN_ID, &path).unwrap();
    let prepared = prepare(browser.path(), &[], std::slice::from_ref(&own), None);
    assert!(prepared.said.is_empty(), "{:?}", prepared.said);
    let [loaded] = &prepared.loaded[..] else {
        panic!("{prepared:?}");
    };
    assert_eq!(
        (loaded.title.as_str(), loaded.id.as_str()),
        ("my-tool", OWN_ID)
    );
    assert_eq!(loaded.version, "2.0.0");
    assert_eq!(
        loaded.source,
        Source::Own {
            package: path.clone(),
            sha256: sha256(OWN),
            reach: ["*://*/*", "storage", "tabs"].map(str::to_owned).to_vec(),
        }
    );
    assert!(loaded.dir.ends_with(format!("own-{OWN_ID}")));
    let manifest: Value =
        serde_json::from_slice(&fs::read(loaded.dir.join("manifest.json")).unwrap()).unwrap();
    let key = unbase64(manifest["key"].as_str().unwrap());
    assert_eq!(id_of(&sha256(&key)[..16]), OWN_ID);
    assert_eq!(manifest["permissions"], json!(["storage"]));
    assert_eq!(manifest["optional_permissions"], json!(["tabs"]));
    assert_eq!(manifest["host_permissions"], json!(["*://*/*"]));
    assert_eq!(
        manifest["content_scripts"][0]["matches"],
        json!(["*://*/*"])
    );
    assert!(loaded.dir.join("c.js").is_file());
    // The package stays where the person keeps it, and nothing of it is kept in `browser/`.
    assert_eq!(fs::read(&path).unwrap(), OWN);
    assert!(!browser.path().join("extensions/my-tool").exists());
}

#[test]
fn its_own_developer_key_in_its_manifest_loads_and_another_is_refused() {
    let browser = Scratch::new("ownprepare");
    let packages = Scratch::new("ownpackages");
    let keyed = package(packages.path(), "own-keyed.crx", OWN_KEYED);
    let own = Own::new("my-tool", OWN_ID, &keyed).unwrap();
    let prepared = prepare(browser.path(), &[], &[own], None);
    assert!(prepared.said.is_empty(), "{:?}", prepared.said);
    assert_eq!(prepared.loaded[0].version, "2.0.1");
    // The test extension's package names "QUJD", not its developer key.
    let other = package(packages.path(), "keyed.crx", KEYED);
    let own = Own::new("other", TEST.id, &other).unwrap();
    let prepared = prepare(browser.path(), &[], &[own], None);
    assert!(prepared.loaded.is_empty());
    assert_eq!(
        prepared.said,
        ["other was not loaded: its manifest names a key that is not its developer key"]
    );
}

#[test]
fn a_refused_own_package_is_said_and_the_pinned_ones_and_others_still_load() {
    let browser = Scratch::new("ownprepare");
    let packages = Scratch::new("ownpackages");
    let path = package(packages.path(), "own.crx", OWN);
    let good = Own::new("good", OWN_ID, &path).unwrap();
    let twice = Own::new("twice", OWN_ID, &path).unwrap();
    let wrong = Own::new("wrong", TEST.id, &path).unwrap();
    let missing = Own::new(
        "missing",
        "abcdefghijklmnopabcdefghijklmnop",
        &packages.path().join("none.crx"),
    )
    .unwrap();
    let prepared = prepare(browser.path(), &[], &[good, twice, wrong, missing], None);
    let titles: Vec<&str> = prepared.loaded.iter().map(|l| l.title.as_str()).collect();
    assert_eq!(titles, ["good"]);
    let said = |start: &str| prepared.said.iter().any(|said| said.starts_with(start));
    assert_eq!(prepared.said.len(), 3, "{:?}", prepared.said);
    assert!(said(
        "twice was not loaded: another of your extensions has its ID"
    ));
    assert!(said(
        "wrong was not loaded: the package is signed by the key of ID"
    ));
    assert!(said(
        "missing was not loaded: the package could not be read"
    ));
    // Nothing of a refused one is left in the start's directory.
    let run = prepared.loaded[0].dir.parent().unwrap();
    let left: Vec<_> = fs::read_dir(run)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from(format!("own-{OWN_ID}"))]);
}
