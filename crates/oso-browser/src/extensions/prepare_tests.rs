//! The tests of getting the extensions ready for a start of CEF, from packages kept in a
//! scratch directory.
//!
//! Must not depend on: the network or the person's state directory.

use std::fs;
use std::path::Path;

use serde_json::Value;

use super::prepare_with;
use crate::extensions::crx::{id_of, sha256};
use crate::extensions::store::Store;
use crate::extensions::testing::{KEYED, NEWER, PACKAGE, PUBLISHER, Scratch, TEST};
use crate::extensions::{Page, Version};

/// Keeps `package` as `version` of the test extension in `browser`.
fn keep(browser: &Path, version: &str, package: &[u8]) {
    let store = Store::open(browser).unwrap();
    let file = browser.join("extensions/incoming.crx");
    fs::write(&file, package).unwrap();
    store
        .keep(&TEST, &Version::parse(version).unwrap(), &file)
        .unwrap();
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
        let n = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |n, (i, &d)| n | u32::from(d) << (18 - 6 * i));
        let bytes = n.to_be_bytes();
        out.extend_from_slice(&bytes[1..chunk.len()]);
    }
    out
}

#[test]
fn the_newest_package_is_unpacked_afresh_with_the_key_that_gives_its_id() {
    let browser = Scratch::new("extprepare");
    keep(browser.path(), "1.2.3", PACKAGE);
    keep(browser.path(), "1.2.4", NEWER);
    let prepared = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert!(prepared.said.is_empty(), "{:?}", prepared.said);
    let [loaded] = &prepared.loaded[..] else {
        panic!("{prepared:?}");
    };
    assert_eq!(loaded.version, "1.2.4");
    assert_eq!(loaded.id, TEST.id);
    assert_eq!(
        loaded.pages,
        [
            Page {
                label: "popup",
                path: "popup.html".into()
            },
            Page {
                label: "settings",
                path: "options.html".into()
            },
        ]
    );
    let manifest: Value =
        serde_json::from_slice(&fs::read(loaded.dir.join("manifest.json")).unwrap()).unwrap();
    let key = unbase64(manifest["key"].as_str().unwrap());
    assert_eq!(id_of(&sha256(&key)[..16]), TEST.id);
    assert!(loaded.dir.join("js/a.js").is_file());
    // Only the unpacked directory is left in this start's own.
    let run = loaded.dir.parent().unwrap();
    let names: Vec<_> = fs::read_dir(run)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["test"]);
    // The next start unpacks into another directory, and keeps this one while it is held.
    let next = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert_ne!(next.loaded[0].dir, loaded.dir);
    assert!(loaded.dir.is_dir());
    let gone = loaded.dir.clone();
    drop(prepared);
    let third = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert!(!gone.exists(), "a start no one holds is removed");
    drop((next, third));
}

#[test]
fn a_kept_package_that_fails_is_said_and_the_one_before_loads() {
    let browser = Scratch::new("extprepare");
    keep(browser.path(), "1.2.3", PACKAGE);
    let mut changed = NEWER.to_vec();
    let last = changed.len() - 1;
    changed[last] ^= 1;
    keep(browser.path(), "1.2.4", &changed);
    let prepared = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert_eq!(
        prepared.said,
        ["Test 1.2.4 was not loaded: a proof's signature does not verify"]
    );
    assert_eq!(prepared.loaded[0].version, "1.2.3");
    // A package kept under another version than its manifest's is refused too.
    let browser = Scratch::new("extprepare");
    keep(browser.path(), "1.2.5", PACKAGE);
    let prepared = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert_eq!(
        prepared.said,
        ["Test 1.2.5 was not loaded: its manifest gives another version"]
    );
    assert!(prepared.loaded.is_empty());
    drop(prepared);
    // And one whose manifest names a key of its own.
    let browser = Scratch::new("extprepare");
    keep(browser.path(), "1.2.5", KEYED);
    let prepared = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert_eq!(
        prepared.said,
        ["Test 1.2.5 was not loaded: its manifest names a key of its own"]
    );
}

#[test]
fn an_extension_not_fetched_yet_is_said_and_none_wanted_does_nothing() {
    let browser = Scratch::new("extprepare");
    let prepared = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    assert!(prepared.loaded.is_empty());
    assert!(prepared.said[0].starts_with("Test is not fetched yet"));
    drop(prepared);
    let left = prepare_with(browser.path(), &[(&TEST, &[PUBLISHER])]);
    let run = browser.path().join("extensions-run");
    let held = std::fs::read_dir(&run).unwrap().count();
    drop(left);
    let none = prepare_with(browser.path(), &[]);
    assert!(none.loaded.is_empty() && none.said.is_empty() && !none.holds_a_run());
    // A start that loads none still sets aside the copies no one holds.
    let hex_named = |name: &str| name.len() == 16 && name.bytes().all(|b| b.is_ascii_hexdigit());
    let copies = std::fs::read_dir(&run)
        .unwrap()
        .filter(|e| hex_named(&e.as_ref().unwrap().file_name().to_string_lossy()))
        .count();
    assert!(held >= 1);
    assert_eq!(copies, 0);
}

/// oso's dev-only probe, as a dev build gives it.
const PROBE: crate::extensions::Probe = crate::extensions::Probe {
    extension: crate::extensions::Extension {
        name: "oso-probe",
        title: "oso probe",
        id: "igeikjelcenconobjbglhikgaennhdee",
    },
    publisher: PUBLISHER,
    version: "1.1",
    package: include_bytes!("testdata/probe.crx"),
};

/// The probe, but proved by another publisher.
const STRANGER: crate::extensions::Probe = crate::extensions::Probe {
    extension: crate::extensions::Extension {
        name: "oso-probe",
        title: "oso probe",
        id: "igeikjelcenconobjbglhikgaennhdee",
    },
    publisher: [0; 32],
    version: "1.1",
    package: include_bytes!("testdata/probe.crx"),
};

#[test]
fn the_probe_loads_with_its_stand_in_publisher_only() {
    let browser = Scratch::new("extprobe");
    let prepared = super::prepare(browser.path(), &[], &[], Some(&PROBE));
    assert!(prepared.said.is_empty(), "{:?}", prepared.said);
    let [loaded] = &prepared.loaded[..] else {
        panic!("{prepared:?}");
    };
    assert_eq!(loaded.id, PROBE.extension.id);
    assert_eq!(loaded.pages[0].path, "page.html");
    assert_eq!(loaded.pages[1].path, "options.html");
    drop(prepared);
    let other = Scratch::new("extprobe");
    let refused = super::prepare(other.path(), &[], &[], Some(&STRANGER));
    assert!(refused.loaded.is_empty());
    assert_eq!(
        refused.said,
        ["oso probe 1.1 was not loaded: it has no proof by the Chrome Web Store"]
    );
}
