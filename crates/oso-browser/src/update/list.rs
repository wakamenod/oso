//! The list of CEF builds, format 1 (`packaging/cef/README.md`): reading its lines strictly,
//! ordering builds by their CEF version, and choosing the one to fetch (ADR 0206, "Updates and
//! signing").
//!
//! Must not depend on: `fetch`, `unpack` or `store`; this only reads text.

use std::cmp::Ordering;
use std::fmt;

/// The list's largest size: it grows by a line or two a week.
pub(super) const LIST_LIMIT: u64 = 1 << 20;

/// The largest build the list may name, as its workflow bounds it.
pub(super) const BUILD_LIMIT: u64 = 400 << 20;

/// Where the builds come from: the only host a build's address may name.
const BUILDS: &str = "https://cef-builds.spotifycdn.com/";

/// A CEF version, such as `158.0.6+g23f1736+chromium-158.0.8127.89`, ordered by CEF's three
/// numbers, then Chromium's four.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Version {
    text: String,
    cef: [u32; 3],
    chromium: [u32; 4],
}

impl Version {
    /// `text` as a version, if it is one: `<a>.<b>.<c>+g<commit>+chromium-<d>.<e>.<f>.<g>`,
    /// with the commit 7 to 40 lowercase hex digits.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('+');
        let cef = numbers::<3>(parts.next()?)?;
        let commit = parts.next()?.strip_prefix('g')?;
        let chromium = numbers::<4>(parts.next()?.strip_prefix("chromium-")?)?;
        let commit_ok = (7..=40).contains(&commit.len())
            && commit
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        (commit_ok && parts.next().is_none()).then(|| Self {
            text: text.to_owned(),
            cef,
            chromium,
        })
    }

    pub(super) fn as_str(&self) -> &str {
        &self.text
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.cef, self.chromium, &self.text).cmp(&(other.cef, other.chromium, &other.text))
    }
}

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

/// `N` decimal numbers joined by dots, each without a sign or a leading zero.
fn numbers<const N: usize>(text: &str) -> Option<[u32; N]> {
    let mut numbers = [0; N];
    let mut parts = text.split('.');
    for number in &mut numbers {
        let part = parts.next()?;
        let plain = !part.is_empty()
            && part.len() <= 9
            && part.bytes().all(|b| b.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'));
        *number = if plain {
            part.parse().ok()?
        } else {
            return None;
        };
    }
    parts.next().is_none().then_some(numbers)
}

/// One build of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Entry {
    pub(super) version: Version,
    pub(super) api_min: u32,
    pub(super) api_last: u32,
    pub(super) address: String,
    pub(super) size: u64,
    /// Lowercase hex.
    pub(super) sha256: String,
    /// When the list's workflow checked the build and listed it, in seconds since the epoch.
    pub(super) listed: u64,
    /// The line as the list gives it.
    pub(super) line: String,
}

impl Entry {
    /// Whether the build serves API version `api`.
    pub(super) fn serves(&self, api: u32) -> bool {
        (self.api_min..=self.api_last).contains(&api)
    }

    /// The tarball's file name, as its address gives it with `+` written out.
    pub(super) fn file_name(&self) -> String {
        format!("{}.tar.bz2", distribution(self.version.as_str()))
    }
}

/// The name of the distribution of `version`, the tarball's top directory.
pub(super) fn distribution(version: &str) -> String {
    format!("cef_binary_{version}_macosarm64_minimal")
}

/// The address a build of `version` must have: made from the version, not taken from the list,
/// so that only Spotify's host is ever asked.
fn address_of(version: &Version) -> String {
    let name = distribution(&version.as_str().replace('+', "%2B"));
    format!("{BUILDS}{name}.tar.bz2")
}

/// The builds the list gives, in its order. A line of another kind, a comment and an empty
/// line are skipped; a `cef` line that breaks the format is skipped and counted, so that one bad
/// line does not stop updates.
pub(super) fn parse(text: &str) -> (Vec<Entry>, usize) {
    let mut entries = Vec::new();
    let mut broken = 0;
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') || !line.starts_with("cef ") {
            continue;
        }
        match entry(line) {
            Some(entry) => entries.push(entry),
            None => broken += 1,
        }
    }
    (entries, broken)
}

/// The one build of `version` in `text`, read as an install reads the list (ADR 0206, B1b's
/// and B7b's shared rule): only printable ASCII and newlines; every line but an empty one and a
/// comment a build in the format, refusing the whole list otherwise; exactly one line for
/// `version`; and that build serving API version `api`. Stricter than [`parse`], which the daily
/// check uses, as what is signed rests on it.
///
/// # Errors
///
/// Why the list gives no such build, in words for the person.
pub(super) fn the_one(text: &str, version: &str, api: u32) -> Result<Entry, String> {
    if !text
        .bytes()
        .all(|b| b == b'\n' || (b' '..=b'~').contains(&b))
    {
        return Err("the list holds characters other than printable ASCII".to_owned());
    }
    let mut found = Vec::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry = entry(line).ok_or("the list has a line not in its format")?;
        if entry.version.as_str() == version {
            found.push(entry);
        }
    }
    let count = found.len();
    let entry = found
        .pop()
        .filter(|_| count == 1)
        .ok_or_else(|| format!("the list has {count} lines for CEF {version}, not one"))?;
    if !entry.serves(api) {
        return Err(format!(
            "CEF {version} serves API versions {} to {}, not oso's {api}",
            entry.api_min, entry.api_last
        ));
    }
    Ok(entry)
}

/// `line` as a build, if it holds to the format.
fn entry(line: &str) -> Option<Entry> {
    let fields: Vec<&str> = line.split(' ').collect();
    let [
        "cef",
        version,
        api_min,
        api_last,
        address,
        size,
        sha256,
        appeared,
        listed,
    ] = fields.as_slice()
    else {
        return None;
    };
    let version = Version::parse(version)?;
    let [api_min, api_last] = [api_min, api_last].map(|api| numbers::<1>(api).map(|[n]| n));
    let (api_min, api_last) = (api_min?, api_last?);
    let size = numbers::<1>(size).map(|[n]| u64::from(n))?;
    let sha_ok = sha256.len() == 64
        && sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    let fits = api_min <= api_last && (1..=BUILD_LIMIT).contains(&size);
    timestamp(appeared)?;
    let listed = timestamp(listed)?;
    (sha_ok && fits && *address == address_of(&version)).then(|| Entry {
        api_min,
        api_last,
        address: (*address).to_owned(),
        size,
        sha256: (*sha256).to_owned(),
        listed,
        line: line.to_owned(),
        version,
    })
}

/// `2026-11-25T05:31:04Z` in seconds since the epoch.
pub(super) fn timestamp(text: &str) -> Option<u64> {
    let bytes = text.as_bytes();
    let shape = bytes.len() == 20
        && bytes.iter().enumerate().all(|(i, &b)| match i {
            4 | 7 => b == b'-',
            10 => b == b'T',
            13 | 16 => b == b':',
            19 => b == b'Z',
            _ => b.is_ascii_digit(),
        });
    if !shape {
        return None;
    }
    let field = |from: usize, to: usize| text.get(from..to)?.parse::<u64>().ok();
    let (year, month, day) = (field(0, 4)?, field(5, 7)?, field(8, 10)?);
    let (hour, minute, second) = (field(11, 13)?, field(14, 16)?, field(17, 19)?);
    let valid = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    valid.then(|| days_from_civil(year, month, day) * 86_400 + hour * 3600 + minute * 60 + second)
}

/// Days from 1970-01-01 to the given date of the proleptic Gregorian calendar, from 1970 on
/// (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: u64, month: u64, day: u64) -> u64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year / 400;
    let of_era = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_era_days - 719_468
}

/// The builds to fetch for API version `api`, newest first: those that serve it, are not in
/// `bad`, and are newer than `kept`, if given.
pub(super) fn newer<'a>(
    entries: &'a [Entry],
    api: u32,
    bad: &[String],
    kept: Option<&Version>,
) -> Vec<&'a Entry> {
    let mut newer: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.serves(api) && !is_bad(e, bad) && kept.is_none_or(|k| e.version > *k))
        .collect();
    newer.sort_by(|a, b| b.version.cmp(&a.version));
    newer
}

/// The newest build of all, if it no longer serves API version `api`: oso itself needs
/// updating.
pub(super) fn beyond(entries: &[Entry], api: u32) -> Option<&Entry> {
    entries
        .iter()
        .max_by(|a, b| a.version.cmp(&b.version))
        .filter(|newest| !newest.serves(api))
}

/// When oso's build `have` is no longer the newest of those that serve API version `api`
/// and are not in `bad`: the newest of them, and when the first build newer than `have` among
/// them was listed, the day the count of ADR 0206's seven days starts. `None` while `have`
/// is the newest.
pub(super) fn behind<'a>(
    entries: &'a [Entry],
    api: u32,
    bad: &[String],
    have: &Version,
) -> Option<(&'a Entry, u64)> {
    let newer = || {
        entries
            .iter()
            .filter(|e| e.serves(api) && !is_bad(e, bad) && e.version > *have)
    };
    let newest = newer().max_by(|a, b| a.version.cmp(&b.version))?;
    let since = newer().map(|e| e.listed).min()?;
    Some((newest, since))
}

fn is_bad(entry: &Entry, bad: &[String]) -> bool {
    bad.iter().any(|b| b == entry.version.as_str())
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
