//! The index of dists, `dists.txt` (ADR 0211), read strictly: printable ASCII and newlines, at
//! most 64 KiB, `oso-dists 1` and then one line per build in rising N,
//! `dist N VERSION CEF SIZE SHA256 ASSET DATE`. One line that does not fit, and the whole index
//! is unread, as `packaging/macos/dist-publish.sh index-add` refuses to write it.
//!
//! Must not depend on: the fetching, the keychain or the files; it reads text it is given.

use super::super::list::Version;

/// The most bytes the index may hold.
pub(super) const LIMIT: u64 = 64 << 10;

/// The largest zip a line may name: 600 MiB.
pub(super) const MOST_SIZE: u64 = 629_145_600;

/// One build of the index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Line {
    /// Its number, the N of its tag `dist-N`.
    pub(super) number: u32,
    /// oso's version, as its `CFBundleShortVersionString` holds it.
    pub(super) version: String,
    /// The CEF it holds.
    pub(super) cef: Version,
    /// The zip's bytes.
    pub(super) size: u64,
    /// The zip's SHA-256, in lowercase hex.
    pub(super) sha256: String,
    /// The release asset's id.
    pub(super) asset: u64,
}

/// The builds `text` lists, in rising N: none for an index with no build yet.
///
/// # Errors
///
/// Why the index is not read, in words for the person; never the index's own text.
pub(super) fn parse(text: &[u8]) -> Result<Vec<Line>, String> {
    if text.len() as u64 > LIMIT {
        return Err("the index is too large".to_owned());
    }
    if !text
        .iter()
        .all(|&b| b == b'\n' || (b' '..=b'~').contains(&b))
    {
        return Err("the index holds a byte that is not printable ASCII".to_owned());
    }
    let text = std::str::from_utf8(text).map_err(|_| "the index is not text".to_owned())?;
    let body = text
        .strip_suffix('\n')
        .ok_or("the index does not end with a newline")?;
    let mut lines = body.split('\n');
    if lines.next() != Some("oso-dists 1") {
        return Err("the index does not start with `oso-dists 1`".to_owned());
    }
    let mut builds: Vec<Line> = Vec::new();
    for (at, text) in lines.enumerate() {
        let line =
            line(text).ok_or_else(|| format!("line {} of the index does not fit", at + 2))?;
        if builds.last().is_some_and(|last| last.number >= line.number) {
            return Err(format!(
                "dist-{} is not above the line before it in the index",
                line.number
            ));
        }
        builds.push(line);
    }
    Ok(builds)
}

/// One line of the index, if it fits.
fn line(text: &str) -> Option<Line> {
    let fields: Vec<&str> = text.split(' ').collect();
    let ["dist", number, version, cef, size, sha256, asset, date] = fields.as_slice() else {
        return None;
    };
    let size = whole(size, 9)?;
    let fits = is_version(version)
        && (1..=MOST_SIZE).contains(&size)
        && sha256.len() == 64
        && sha256
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        && is_date(date);
    if !fits {
        return None;
    }
    Some(Line {
        number: u32::try_from(whole(number, 9)?).ok()?,
        version: (*version).to_owned(),
        cef: Version::parse(cef)?,
        size,
        sha256: (*sha256).to_owned(),
        asset: whole(asset, 20)?,
    })
}

/// `text` as a whole number from 1, of at most `digits` digits and no leading zero.
fn whole(text: &str, digits: usize) -> Option<u64> {
    let fits = !text.is_empty()
        && text.len() <= digits
        && !text.starts_with('0')
        && text.bytes().all(|b| b.is_ascii_digit());
    if fits { text.parse().ok() } else { None }
}

/// Whether `text` is a version of three numbers of at most 4, 4 and 5 digits.
fn is_version(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 3
        && parts.iter().zip([4, 4, 5]).all(|(part, most)| {
            !part.is_empty() && part.len() <= most && part.bytes().all(|b| b.is_ascii_digit())
        })
}

/// Whether `text` is a date as `YYYY-MM-DD`.
fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, &b)| match at {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        })
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
