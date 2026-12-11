//! The self-built CEF builds a dev install may fetch (ADR 0271, decision 1):
//! `packaging/cef/self-builds.txt`, compiled into oso and read as `list.py` and
//! `browser-bundle.sh` read it, is the trust anchor; `cef-self.txt`, the private repository's
//! index, only says which release asset holds a build, and must agree with the compiled line.
//!
//! Must not depend on: `store`, `install`, `trial`, `whole` or `repository`'s requests; this
//! only reads text.

use super::list::{BUILD_LIMIT, Entry, Version, distribution, timestamp};
use super::repository::day_of;

/// The self-built builds, as the commit oso was built from lists them.
const COMPILED: &str = include_str!("../../../../packaging/cef/self-builds.txt");

/// The most `cef-self.txt` may hold.
pub(super) const INDEX_LIMIT: u64 = 64 << 10;

/// `cef-self.txt`'s first line.
const INDEX_HEADER: &str = "oso-cef-self 1";

/// The most days a line may run after its build, as `list.py` bounds it (ADR 0266).
const MOST_DAYS: i64 = 30;

/// One line of `self-builds.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SelfLine {
    pub(super) version: Version,
    pub(super) api_min: u32,
    pub(super) api_last: u32,
    pub(super) size: u64,
    /// Lowercase hex.
    pub(super) sha256: String,
    /// When the build ended, in seconds since the epoch.
    pub(super) built: u64,
    /// The last day it is fetched, in days since the epoch (UTC).
    pub(super) expires: i64,
    /// The line as the file gives it.
    pub(super) line: String,
}

impl SelfLine {
    /// Whether the build serves API version `api`.
    pub(super) fn serves(&self, api: u32) -> bool {
        (self.api_min..=self.api_last).contains(&api)
    }

    /// Whether its last day was before `today`, in days since the epoch.
    pub(super) fn expired(&self, today: i64) -> bool {
        today > self.expires
    }

    /// The line as a build of the list, for choosing and keeping: no address, as it is never
    /// fetched from Spotify's host, and listed when it was built.
    pub(super) fn entry(&self) -> Entry {
        Entry {
            version: self.version.clone(),
            api_min: self.api_min,
            api_last: self.api_last,
            address: String::new(),
            size: self.size,
            sha256: self.sha256.clone(),
            listed: self.built,
            line: self.line.clone(),
        }
    }
}

/// The lines compiled into this oso; none if the file breaks its format, which `cargo test`
/// refuses.
pub(super) fn compiled() -> Vec<SelfLine> {
    parse(COMPILED).unwrap_or_default()
}

/// The line of `lines` for `version` whose SHA-256 is `sha256`, if any.
pub(super) fn anchor<'a>(
    lines: &'a [SelfLine],
    version: &str,
    sha256: &str,
) -> Option<&'a SelfLine> {
    lines
        .iter()
        .find(|l| l.version.as_str() == version && l.sha256 == sha256)
}

/// The lines of a `self-builds.txt`, read strictly: printable ASCII; every line but an empty
/// one and a comment in the format; at most one a version.
///
/// # Errors
///
/// What breaks the format, in words for the person.
pub(super) fn parse(text: &str) -> Result<Vec<SelfLine>, String> {
    if !printable(text) {
        return Err("self-builds.txt holds characters other than printable ASCII".to_owned());
    }
    let mut lines: Vec<SelfLine> = Vec::new();
    for text in text.lines() {
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let line = self_line(text).ok_or_else(|| format!("not a self-builds line: {text}"))?;
        if lines.iter().any(|l| l.version == line.version) {
            return Err(format!(
                "self-builds.txt has two lines for {}",
                line.version
            ));
        }
        lines.push(line);
    }
    Ok(lines)
}

/// `text` as a self-builds line, if it holds to the format.
fn self_line(text: &str) -> Option<SelfLine> {
    let fields: Vec<&str> = text.split(' ').collect();
    let [
        "self",
        version,
        api_min,
        api_last,
        file,
        size,
        sha256,
        built,
        expires,
    ] = fields.as_slice()
    else {
        return None;
    };
    let version = Version::parse(version)?;
    let api = |text: &str| {
        (text.len() == 5 && digits(text))
            .then(|| text.parse::<u32>().ok())
            .flatten()
    };
    let (api_min, api_last) = (api(api_min)?, api(api_last)?);
    let size = number(size)?;
    let built = timestamp(built)?;
    let expires = date(expires)?;
    let built_day = i64::try_from(built / 86_400).ok()?;
    let fits = api_min <= api_last
        && (1..=BUILD_LIMIT).contains(&size)
        && is_sha256(sha256)
        && *file == format!("{}.tar.bz2", distribution(version.as_str()))
        && (0..=MOST_DAYS).contains(&(expires - built_day));
    fits.then(|| SelfLine {
        version,
        api_min,
        api_last,
        size,
        sha256: (*sha256).to_owned(),
        built,
        expires,
        line: text.to_owned(),
    })
}

/// One build `cef-self.txt` says the private repository holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Published {
    pub(super) version: String,
    pub(super) size: u64,
    pub(super) sha256: String,
    /// The release asset's id.
    pub(super) asset: u64,
}

/// The lines of `cef-self.txt`, read as `dist-publish.sh` writes them: at most
/// [`INDEX_LIMIT`] of printable ASCII, the header, then `self VERSION SIZE SHA256 ASSET DATE`
/// lines, each SHA-256 once. One bad line makes the whole index unread.
///
/// # Errors
///
/// What breaks the format, in words for the person.
pub(super) fn parse_index(text: &str) -> Result<Vec<Published>, String> {
    if text.len() as u64 > INDEX_LIMIT || !printable(text) {
        return Err("cef-self.txt is too large or not printable ASCII".to_owned());
    }
    let mut lines = text.lines();
    if lines.next() != Some(INDEX_HEADER) {
        return Err(format!("cef-self.txt does not begin with {INDEX_HEADER}"));
    }
    let mut published: Vec<Published> = Vec::new();
    for text in lines {
        let line = published_line(text)
            .ok_or_else(|| format!("cef-self.txt has a line not in its format: {text}"))?;
        if published.iter().any(|p| p.sha256 == line.sha256) {
            return Err(format!("cef-self.txt names {} twice", line.sha256));
        }
        published.push(line);
    }
    Ok(published)
}

/// `text` as a line of `cef-self.txt`, if it holds to the format.
fn published_line(text: &str) -> Option<Published> {
    let fields: Vec<&str> = text.split(' ').collect();
    let ["self", version, size, sha256, asset, published] = fields.as_slice() else {
        return None;
    };
    Version::parse(version)?;
    let size = number(size)?;
    let asset = (asset.len() <= 20).then(|| number(asset)).flatten()?;
    date(published)?;
    ((1..=BUILD_LIMIT).contains(&size) && is_sha256(sha256)).then(|| Published {
        version: (*version).to_owned(),
        size,
        sha256: (*sha256).to_owned(),
        asset,
    })
}

/// The line of `published` for the build `line` names, checked against it.
///
/// # Errors
///
/// That the index has none, or one that does not agree with the compiled line.
pub(super) fn find<'a>(
    published: &'a [Published],
    line: &SelfLine,
) -> Result<&'a Published, String> {
    let found = published
        .iter()
        .find(|p| p.sha256 == line.sha256)
        .ok_or_else(|| {
            format!(
                "CEF {} is not published in the private repository yet",
                line.version
            )
        })?;
    if found.version != line.version.as_str() || found.size != line.size {
        return Err(format!(
            "cef-self.txt's line for CEF {} is not the line compiled into oso",
            line.version
        ));
    }
    Ok(found)
}

/// `YYYY-MM-DD` in days since the epoch.
fn date(text: &str) -> Option<i64> {
    let shape = text.len() == 10
        && text.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    shape.then(|| day_of(text)).flatten()
}

/// A decimal number without a sign or a leading zero.
fn number(text: &str) -> Option<u64> {
    let plain = !text.is_empty() && digits(text) && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok()).flatten()
}

fn digits(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit())
}

fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn printable(text: &str) -> bool {
    text.bytes()
        .all(|b| b == b'\n' || (b' '..=b'~').contains(&b))
}

#[cfg(test)]
#[path = "self_list_tests.rs"]
mod tests;
