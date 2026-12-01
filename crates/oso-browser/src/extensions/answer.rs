//! The Chrome Web Store update service's answer for one extension (ADR 0206, step B5): what
//! oso asks it, and the version, address, size and SHA-256 its `updatecheck` gives. The answer
//! is untrusted text: it is read only as printable ASCII, at most [`MOST_ANSWER`] bytes, its one
//! `app` must be the one asked for, and its address must be a package on the store's own host.
//! None of it is trusted for what the package is: the package's CRX3 proofs are.
//!
//! Must not depend on: `crx`, `store` or `manifest`; it reads text only.

use super::Version;

/// The most bytes of an answer read: one is about 1 KiB.
pub(super) const MOST_ANSWER: u64 = 64 << 10;
/// The most bytes of a package fetched: uBlock Origin Lite's is about 9 MB, 1Password's 18 MB.
pub(super) const MOST_PACKAGE: u64 = 96 << 20;
/// Where a package must be.
const PACKAGES: &str = "https://clients2.googleusercontent.com/crx/blobs/";
/// The most bytes of a package's address.
const MOST_ADDRESS: usize = 2048;

/// What the service answered.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Answer {
    /// A package, which may be newer than the one kept.
    Offer(Offer),
    /// Nothing new.
    NoUpdate,
    /// The store no longer has the extension (`error-unknownApplication`), as when it was
    /// taken down: the versions kept are not loaded again.
    Withdrawn,
}

/// What the service offers.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Offer {
    pub(super) version: Version,
    pub(super) address: String,
    pub(super) size: u64,
    pub(super) sha256: String,
}

/// The address that asks the service for extension `id`'s newest package for Chromium
/// `chromium`: only what its protocol needs, the browser's version, the package format and the
/// one ID, so nothing else about the person or their machine.
pub(super) fn address(id: &str, chromium: &str) -> String {
    format!(
        "https://clients2.google.com/service/update2/crx?prodversion={chromium}&acceptformat=crx3&x=id%3D{id}%26uc"
    )
}

/// What the answer `text` says of extension `id`.
///
/// # Errors
///
/// Why the answer is refused, in words for the person.
pub(super) fn read(text: &str, id: &str) -> Result<Answer, String> {
    if !text
        .bytes()
        .all(|b| b == b'\n' || b == b'\r' || b == b'\t' || (b' '..=b'~').contains(&b))
    {
        return Err("the store's answer is not plain text".to_owned());
    }
    let app = one(text, "<app ")?;
    if attribute(&app, "appid")? != Some(id) {
        return Err("the store answered for another extension".to_owned());
    }
    match attribute(&app, "status")? {
        Some("ok") => {}
        Some("error-unknownApplication") => return Ok(Answer::Withdrawn),
        _ => return Err("the store does not offer the extension".to_owned()),
    }
    let check = one(text, "<updatecheck ")?;
    match attribute(&check, "status")? {
        Some("noupdate") => return Ok(Answer::NoUpdate),
        Some("ok") => {}
        _ => return Err("the store gives no package".to_owned()),
    }
    let missing = |name: &str| format!("the store's answer has no {name}");
    let version = attribute(&check, "version")?.ok_or_else(|| missing("version"))?;
    let version = Version::parse(version).ok_or("the store's answer has a broken version")?;
    let address = attribute(&check, "codebase")?.ok_or_else(|| missing("address"))?;
    if !package_address(address) {
        return Err("the store's answer names a package elsewhere".to_owned());
    }
    let size = attribute(&check, "size")?.ok_or_else(|| missing("size"))?;
    let size = (size.len() <= 12 && size.bytes().all(|b| b.is_ascii_digit()))
        .then(|| size.parse::<u64>().ok())
        .flatten()
        .filter(|&size| size > 0 && size <= MOST_PACKAGE)
        .ok_or("the store's answer gives a package size oso does not take")?;
    let sha256 = attribute(&check, "hash_sha256")?.ok_or_else(|| missing("SHA-256"))?;
    if sha256.len() != 64
        || !sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err("the store's answer has a broken SHA-256".to_owned());
    }
    Ok(Answer::Offer(Offer {
        version,
        address: address.to_owned(),
        size,
        sha256: sha256.to_owned(),
    }))
}

/// Whether `address` is a package on the store's host, in plain characters.
fn package_address(address: &str) -> bool {
    let Some(rest) = address.strip_prefix(PACKAGES) else {
        return false;
    };
    address.len() <= MOST_ADDRESS
        && rest.ends_with(".crx")
        && !rest.contains("..")
        && !rest.contains("//")
        && rest
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'))
}

/// The attributes of the one element `start` opens, up to its `>`.
///
/// # Errors
///
/// If there is none, or more than one.
fn one(text: &str, start: &str) -> Result<String, String> {
    let mut found = text.match_indices(start);
    let (at, _) = found
        .next()
        .ok_or("the store's answer is not one oso reads")?;
    if found.next().is_some() {
        return Err("the store's answer is not one oso reads".to_owned());
    }
    let rest = &text[at + start.len()..];
    let end = rest
        .find('>')
        .ok_or("the store's answer is not one oso reads")?;
    Ok(rest[..end].to_owned())
}

/// The value of the attribute `name` among `attributes`, `name="value"` pairs.
///
/// # Errors
///
/// If they cannot be read as such, a value holds `<` or `&`, or `name` comes twice.
fn attribute<'a>(attributes: &'a str, name: &str) -> Result<Option<&'a str>, String> {
    let broken = || "the store's answer is not one oso reads".to_owned();
    let mut rest = attributes.trim_start();
    let mut value = None;
    while !rest.is_empty() && rest != "/" {
        let (found, after) = rest.split_once('=').ok_or_else(broken)?;
        let name_ok = !found.is_empty()
            && found
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b':'));
        let after = after.strip_prefix('"').ok_or_else(broken)?;
        let (text, after) = after.split_once('"').ok_or_else(broken)?;
        if !name_ok || text.contains(['<', '&']) {
            return Err(broken());
        }
        if found == name {
            if value.is_some() {
                return Err(broken());
            }
            value = Some(text);
        }
        rest = after.trim_start();
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::{Answer, Offer, Version, address, read};

    const ID: &str = "ddkjiahejlhfcafbddmgiahcphecmpfh";

    fn answer(check: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><gupdate xmlns="http://www.google.com/update2/response" protocol="2.0" server="prod"><daystart elapsed_days="7274" elapsed_seconds="3565"/><app appid="{ID}" cohort="1::" cohortname="" status="ok">{check}</app></gupdate>"#
        )
    }

    const OK: &str = r#"<updatecheck _esbAllowlist="true" codebase="https://clients2.googleusercontent.com/crx/blobs/ARGaeZK8-x_y/DDKJ_2026_1124_1811_0.crx" fp="1.5a65" hash_sha256="5a6592fe33d59d1ffa2ef2e52ba5b40fdc7369f1b2df73be19aefaaa1ae01508" protected="0" size="9173547" status="ok" version="2026.1124.1811"/>"#;

    #[test]
    fn the_address_asks_for_one_id_with_the_browsers_version_only() {
        assert_eq!(
            address(ID, "158.0.8127.89"),
            format!(
                "https://clients2.google.com/service/update2/crx?prodversion=158.0.8127.89&acceptformat=crx3&x=id%3D{ID}%26uc"
            )
        );
    }

    #[test]
    fn a_real_shaped_answer_gives_its_offer() {
        assert_eq!(
            read(&answer(OK), ID),
            Ok(Answer::Offer(Offer {
                version: Version::parse("2026.1124.1811").unwrap(),
                address: "https://clients2.googleusercontent.com/crx/blobs/ARGaeZK8-x_y/DDKJ_2026_1124_1811_0.crx".into(),
                size: 9_173_547,
                sha256: "5a6592fe33d59d1ffa2ef2e52ba5b40fdc7369f1b2df73be19aefaaa1ae01508".into(),
            }))
        );
        assert_eq!(
            read(&answer(r#"<updatecheck status="noupdate"/>"#), ID),
            Ok(Answer::NoUpdate)
        );
        let gone = answer("").replace("status=\"ok\"", "status=\"error-unknownApplication\"");
        assert_eq!(read(&gone, ID), Ok(Answer::Withdrawn));
    }

    #[test]
    fn answers_oso_does_not_take_are_refused() {
        let other = OK.replace("clients2.googleusercontent.com", "example.com");
        let cases = [
            answer(OK).replace(ID, "aeblfdkhhhdcdjpifhhbdiojplfjncoa"),
            answer(&other),
            answer(&OK.replace("_0.crx", "_0.zip")),
            answer(&OK.replace("blobs/", "blobs/../")),
            answer(&OK.replace("9173547", "999999999999")),
            answer(&OK.replace("2026.1124.1811", "2026.1124.x")),
            answer(&OK.replace("5a6592fe", "5A6592FE")),
            answer(&OK.replace(r#"size="9173547""#, r#"size="1" size="2""#)),
            answer(&OK.replace("fp=\"1.5a65\"", "fp=\"&amp;\"")),
            answer(&format!("{OK}{OK}")),
            answer(&OK.replace("status=\"ok\"", "status=\"error-internal\"")),
            answer(OK).replace("é", "") + "\u{7f}",
            String::new(),
        ];
        for case in cases {
            assert!(read(&case, ID).is_err(), "{case}");
        }
    }
}
