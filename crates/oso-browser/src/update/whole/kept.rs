//! What a dist's check keeps (ADR 0212): a verified dist waiting in `browser/dist/<N>/`, moved
//! in whole, found again by a later check, and removed once it is no longer the one to wait;
//! the numbers in `browser/dist/bad`, read and added to; and the bundle's `Info.plist`, read strictly.
//!
//! Must not depend on: the fetching, the keychain or the signatures.

use std::fs;
use std::io::{self, Read as _};
use std::os::unix::fs::DirBuilderExt as _;
use std::path::Path;

use super::super::list::Version;
use super::AppBuild;
use super::index::Line;
use crate::fetching::{random_name, remove_tree};

/// The numbers of dists rolled back, in `browser/dist/`, never fetched again.
const BAD: &str = "bad";
/// What a waiting dist's directory holds besides `oso.app`: its number, version, CEF and
/// SHA-256, a line each.
const WAITING: &str = "waiting";
/// The most of an `Info.plist` read.
const PLIST_LIMIT: u64 = 64 << 10;

/// Moves the verified `app` into `browser/dist/<N>/`, with what it is beside it.
pub(super) fn keep(dir: &Path, app: &Path, line: &Line) -> Result<(), String> {
    let fail = |e: io::Error| format!("it could not be kept: {e}");
    let staging = dir.join(format!(".keep-{}", random_name().map_err(fail)?));
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&staging)
        .map_err(fail)?;
    let moved = fs::rename(app, staging.join("oso.app")).and_then(|()| {
        fs::write(
            staging.join(WAITING),
            format!(
                "{}\n{}\n{}\n{}\n",
                line.number,
                line.version,
                line.cef.as_str(),
                line.sha256
            ),
        )
    });
    let target = dir.join(line.number.to_string());
    let placed = moved.and_then(|()| {
        if fs::symlink_metadata(&target).is_ok() {
            remove_tree(&target)?;
        }
        fs::rename(&staging, &target)
    });
    if let Err(e) = placed {
        let _ = remove_tree(&staging);
        return Err(fail(e));
    }
    Ok(())
}

/// The dist waiting in `dir`, if one is there whole.
pub(super) fn waiting_in(dir: &Path) -> Option<AppBuild> {
    let list = fs::read_dir(dir).ok()?;
    for item in list.flatten() {
        let name = item.file_name();
        let Some(n) = name.to_str().and_then(number) else {
            continue;
        };
        let path = item.path();
        let whole = fs::symlink_metadata(path.join("oso.app")).is_ok_and(|m| m.is_dir());
        let text = read_limited(&path.join(WAITING), 1024).ok()?;
        let text = String::from_utf8(text).ok()?;
        let fields: Vec<&str> = text.lines().collect();
        if let [number_text, version, cef, sha256] = fields.as_slice()
            && whole
            && number(number_text) == Some(n)
            && Version::parse(cef).is_some()
        {
            return Some(AppBuild {
                number: n,
                version: (*version).to_owned(),
                cef: (*cef).to_owned(),
                sha256: (*sha256).to_owned(),
            });
        }
    }
    None
}

/// Removes every dist in `dir` but `keep`'s, and the leftovers of a keep that did not end.
pub(super) fn prune(dir: &Path, keep: Option<u32>) {
    let Ok(list) = fs::read_dir(dir) else {
        return;
    };
    for item in list.flatten() {
        let name = item.file_name();
        let name = name.to_string_lossy();
        let stale = match number(&name) {
            Some(n) => Some(n) != keep,
            None => name.starts_with(".keep-"),
        };
        if stale {
            let _ = remove_tree(&item.path());
        }
    }
}

/// Adds `number` to `browser/dist/bad`, with `dir` `browser/dist/`, made if missing: that dist
/// is never fetched or installed again.
///
/// # Errors
///
/// If the file could not be written.
pub(super) fn mark_bad(dir: &Path, number: u32) -> io::Result<()> {
    use std::io::Write as _;
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    if read_bad(dir).contains(&number) {
        return Ok(());
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(BAD))?;
    writeln!(file, "{number}")?;
    file.sync_all()
}

/// The numbers `browser/dist/bad` names.
pub(super) fn read_bad(dir: &Path) -> Vec<u32> {
    read_limited(&dir.join(BAD), 64 << 10)
        .ok()
        .and_then(|text| String::from_utf8(text).ok())
        .map(|text| text.lines().filter_map(number).collect())
        .unwrap_or_default()
}

/// `text` as a build number: 1 to 9 digits, no leading zero.
pub(super) fn number(text: &str) -> Option<u32> {
    let fits = !text.is_empty()
        && text.len() <= 9
        && !text.starts_with('0')
        && text.bytes().all(|b| b.is_ascii_digit());
    if fits { text.parse().ok() } else { None }
}

/// The file at `path`, refused past `limit` bytes.
pub(super) fn read_limited(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other("it is too large"));
    }
    Ok(bytes)
}

/// The bundle `app`'s `Info.plist`, as text.
pub(super) fn read_plist(app: &Path) -> io::Result<String> {
    let bytes = read_limited(&app.join("Contents/Info.plist"), PLIST_LIMIT)?;
    String::from_utf8(bytes).map_err(|_| io::Error::other("it is not text"))
}

/// The string `plist`, an XML property list as oso's bundles hold it, gives `key`: only if
/// the key is there once, followed by a string of printable ASCII with no markup in it.
pub(super) fn plist_string(plist: &str, key: &str) -> Option<String> {
    let tag = format!("<key>{key}</key>");
    if plist.matches(&tag).count() != 1 {
        return None;
    }
    let after = plist.split_once(&tag)?.1.trim_start();
    let value = after.strip_prefix("<string>")?.split_once("</string>")?.0;
    let plain = !value.is_empty()
        && value.len() <= 256
        && value
            .bytes()
            .all(|b| (b' '..=b'~').contains(&b) && b != b'<' && b != b'&');
    plain.then(|| value.to_owned())
}
