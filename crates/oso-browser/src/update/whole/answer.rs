//! The text a dist's check sends and reads (ADR 0212): the curl configuration of a request,
//! with the token only when it goes to GitHub's API; what an answer's headers say (its status,
//! its redirect, the token's expiry); and the forms a repository, a token, a redirect's address
//! and a date must have.
//!
//! Must not depend on: the fetching, the keychain, the files or the signatures; it reads and
//! writes text it is given.

use std::time::{SystemTime, UNIX_EPOCH};

use oso_platform::keychain::Secret;

/// The one host a release asset's redirect may name.
pub(super) const ASSETS: &str = "release-assets.githubusercontent.com";
/// The version of GitHub's API asked for.
const API_VERSION: &str = "2022-11-28";
/// The longest address a redirect may give.
const MOST_LOCATION: usize = 4096;

/// A curl configuration asking `address`, with `accept` and `token` when given.
pub(super) fn request(address: &str, accept: Option<&str>, token: Option<&str>) -> Secret {
    let mut config =
        format!("url = \"{address}\"\nheader = \"X-GitHub-Api-Version: {API_VERSION}\"\n");
    if let Some(accept) = accept {
        config.push_str(&format!("header = \"Accept: {accept}\"\n"));
    }
    if let Some(token) = token {
        config.push_str(&format!("header = \"Authorization: Bearer {token}\"\n"));
    }
    Secret::from(config.into_bytes())
}

/// What the headers of an answer said that a check reads.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Answer {
    pub(super) status: Option<u16>,
    pub(super) location: Option<String>,
    /// The token's expiry, as days since 1970-01-01.
    pub(super) expires: Option<i64>,
}

pub(super) fn parse_headers(text: &str) -> Answer {
    let mut answer = Answer::default();
    for (at, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if at == 0 {
            answer.status = line
                .strip_prefix("HTTP/")
                .and_then(|rest| rest.split(' ').nth(1))
                .and_then(|code| code.parse().ok());
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("location") {
            answer.location = Some(value.to_owned());
        } else if name.eq_ignore_ascii_case("github-authentication-token-expiration") {
            answer.expires = value.get(..10).and_then(day_of);
        }
    }
    answer
}

/// Whether `address` is an `https` address of [`ASSETS`] itself: no user, no port, nothing a
/// curl configuration's quotes would read otherwise, at most [`MOST_LOCATION`] bytes.
pub(super) fn is_assets_address(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    address.len() <= MOST_LOCATION
        && host == ASSETS
        && rest[host.len()..].starts_with('/')
        && address
            .bytes()
            .all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\')
}

/// Whether `text` names a repository, `OWNER/NAME`, as GitHub allows them.
pub(super) fn is_repository(text: &str) -> bool {
    let Some((owner, name)) = text.split_once('/') else {
        return false;
    };
    let fits = |part: &str, more: &[u8]| {
        !part.is_empty()
            && part.len() <= 100
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || more.contains(&b))
    };
    fits(owner, b"-") && fits(name, b"-_.") && name != "." && name != ".."
}

/// Whether `text` reads as a GitHub token: letters, digits and `_`, at most 255 of them.
pub(super) fn is_token(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 255
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// The days since 1970-01-01 of `date`, `YYYY-MM-DD`.
pub(super) fn day_of(date: &str) -> Option<i64> {
    let bytes = date.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = date.get(..4)?.parse().ok()?;
    let month: i64 = date.get(5..7)?.parse().ok()?;
    let day: i64 = date.get(8..)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    Some(era * 146_097 + of_cycle - 719_468)
}

/// The days since 1970-01-01 at `now`, in UTC.
pub(super) fn days_since_epoch(now: SystemTime) -> i64 {
    let seconds = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    i64::try_from(seconds / 86_400).unwrap_or(0)
}
