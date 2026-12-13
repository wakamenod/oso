//! The browser's extensions (ADR 0206, "Extensions", step B5): only those oso names in
//! [`EXTENSIONS`], each by the ID its Chrome Web Store package must prove, fetched from the
//! store's update service and verified as Chromium verifies a CRX3 package, with a proof by the
//! store's publisher key. [`check`] fetches new versions on the updater's thread, about once a
//! day; [`prepare`] verifies the newest kept package again at each start of CEF and unpacks it
//! afresh into a directory of that start's own, for `--load-extension`: Chromium writes into a
//! loaded extension's directory, and a process of the same user could change one kept, so
//! nothing unpacked is trusted from one start to the next, and leaves out of that copy the
//! declarative rulesets the extension does not enable (B5c). The person's own extensions
//! ([`Own`], ADR 0311) are verified by their developer key alone, from where the person keeps
//! their packages, and unpacked the same way. [`native_hosts`] writes the one native messaging
//! manifest oso allows, 1Password's, only while 1Password is listed (B5b).
//!
//! Must not depend on: `crate`, the root, which only wires.

mod answer;
mod check;
mod crx;
mod host;
mod manifest;
mod own;
mod prepare;
mod rulesets;
mod store;
#[cfg(test)]
mod testing;
mod unpack;

use std::cmp::Ordering;
use std::fmt;

pub use check::{Fetched, Report, check};
pub use host::native_hosts;
pub use manifest::Page;
pub use own::{Own, verify_own};
pub use prepare::{Loaded, Prepared, Source, prepare};

/// An extension oso may load.
#[derive(Debug, PartialEq, Eq)]
pub struct Extension {
    /// Its name in `config.toml`'s `[browser] extensions` and under `browser/extensions/`.
    pub name: &'static str,
    /// Its name for the person.
    pub title: &'static str,
    /// Its ID, which its package's developer key must give.
    pub id: &'static str,
}

/// The extensions oso pins (ADR 0206, Q12): each from the Chrome Web Store. Beside them, only
/// the person's own load ([`Own`], ADR 0311).
pub const EXTENSIONS: &[Extension] = &[
    Extension {
        name: "ublock-origin-lite",
        title: "uBlock Origin Lite",
        id: "ddkjiahejlhfcafbddmgiahcphecmpfh",
    },
    Extension {
        name: ONE_PASSWORD,
        title: "1Password",
        id: "aeblfdkhhhdcdjpifhhbdiojplfjncoa",
    },
];

/// 1Password's name in `config.toml`, whose host oso names only while it is listed (B5b).
const ONE_PASSWORD: &str = "1password";

/// oso's dev-only probe (ADR 0206, B5b), which a dev build gives [`prepare`]: an extension of
/// oso's own that tries what an extension may open and read outside oso's pages, proved by a
/// stand-in publisher that only dev builds know.
#[derive(Debug)]
pub struct Probe {
    /// The probe, by the ID its package's developer key gives.
    pub extension: Extension,
    /// The SHA-256 of the stand-in publisher's key.
    pub publisher: [u8; 32],
    /// Its version.
    pub version: &'static str,
    /// Its package.
    pub package: &'static [u8],
}

/// The SHA-256 of the Chrome Web Store's publisher key, `ecdsa_2017_public`, as Chromium's
/// `components/crx_file/crx_verifier.cc` names it: every package oso takes has a proof by it.
const PUBLISHER: [u8; 32] = [
    0x61, 0xf7, 0xf2, 0xa6, 0xbf, 0xcf, 0x74, 0xcd, 0x0b, 0xc1, 0xfe, 0x24, 0x97, 0xcc, 0x9b, 0x04,
    0x25, 0x4c, 0x65, 0x8f, 0x79, 0xf2, 0x14, 0x53, 0x92, 0x86, 0x7e, 0xa8, 0x36, 0x63, 0x67, 0xcf,
];

/// The extensions `names` lists that oso has, in [`EXTENSIONS`]' order.
fn wanted(names: &[String]) -> Vec<&'static Extension> {
    EXTENSIONS
        .iter()
        .filter(|extension| names.iter().any(|name| name == extension.name))
        .collect()
}

/// The Chromium version of the CEF build `cef` (`158.0.6+g23f1736+chromium-158.0.8127.89`), as
/// the store's update service is asked with it: four numbers.
fn chromium_of(cef: &str) -> Option<&str> {
    let (_, chromium) = cef.rsplit_once("+chromium-")?;
    let parts: Vec<&str> = chromium.split('.').collect();
    let numbers = parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.len() <= 6 && p.bytes().all(|b| b.is_ascii_digit()));
    numbers.then_some(chromium)
}

/// An extension's version, as Chromium reads one: one to four numbers from 0 to 65535, with
/// no leading zero, joined by dots.
#[derive(Clone, Debug)]
pub(crate) struct Version {
    parts: Vec<u32>,
    text: String,
}

impl Version {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let parts: Option<Vec<u32>> = text
            .split('.')
            .map(|part| {
                let plain = !part.is_empty()
                    && part.len() <= 5
                    && part.bytes().all(|b| b.is_ascii_digit())
                    && (part == "0" || !part.starts_with('0'));
                plain
                    .then(|| part.parse::<u32>().ok())
                    .flatten()
                    .filter(|&n| n <= 65_535)
            })
            .collect();
        let parts = parts.filter(|parts| (1..=4).contains(&parts.len()))?;
        Some(Self {
            parts,
            text: text.to_owned(),
        })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        let at = |v: &Self, i: usize| v.parts.get(i).copied().unwrap_or(0);
        (0..4)
            .map(|i| at(self, i).cmp(&at(other, i)))
            .find(|o| o.is_ne())
            .unwrap_or(Ordering::Equal)
    }
}

impl PartialEq for Version {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Version {}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::{EXTENSIONS, Version, chromium_of, wanted};

    #[test]
    fn versions_read_and_order_as_chromiums() {
        let v = |text| Version::parse(text).unwrap();
        assert!(v("2026.1124.1811") > v("2026.1124.1810"));
        assert!(v("1.10") > v("1.9"));
        assert_eq!(v("1.0").cmp(&v("1")), std::cmp::Ordering::Equal);
        assert_eq!(v("8.12.46.29").to_string(), "8.12.46.29");
        for bad in [
            "",
            "1.",
            ".1",
            "01",
            "1.2.3.4.5",
            "65536",
            "1.x",
            "-1",
            "1 .2",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_chromium_version_comes_from_the_cef_one() {
        assert_eq!(
            chromium_of("158.0.6+g23f1736+chromium-158.0.8127.89"),
            Some("158.0.8127.89")
        );
        assert_eq!(chromium_of("158.0.6+g23f1736"), None);
        assert_eq!(chromium_of("1+chromium-158.0.8127"), None);
        assert_eq!(chromium_of("1+chromium-158.0.8127.8a"), None);
    }

    #[test]
    fn each_extension_has_a_store_id_and_is_wanted_by_name() {
        for extension in EXTENSIONS {
            assert_eq!(extension.id.len(), 32);
            assert!(extension.id.bytes().all(|b| (b'a'..=b'p').contains(&b)));
            assert_eq!(wanted(&[extension.name.to_owned()]), [extension]);
        }
        assert!(wanted(&["other".to_owned()]).is_empty());
    }
}
