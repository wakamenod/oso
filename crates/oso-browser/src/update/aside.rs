//! Bundles kept aside (ADR 0320): where the updater would remove an app bundle that a process
//! still runs from, the build before at the next install or a build rolled back from, it
//! moves it into `browser/kept/<label>-<random>/oso.app` instead, as the system names no code
//! for a running process whose file is gone, and a session's host from it could not be proven
//! again (ADR 0312). Each start and each daily check remove those no process runs from any
//! more. Callers hold the note's lock, so that no install moves a bundle in meanwhile.
//!
//! Must not depend on: the note, the list, fetching a build, the signatures or the keychain.

use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};

use super::install::installed_version;
use super::whole::dist_number;
use crate::fetching::{random_name, remove_tree};

/// The directory in `browser/` of the bundles kept aside.
const KEPT: &str = "kept";

/// Whether a process runs from a directory; an error counts as one that does.
pub(super) type InUse<'a> = &'a dyn Fn(&Path) -> io::Result<bool>;

/// What [`remove_or_keep`] did.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Done {
    Removed,
    /// Kept aside at this path, the bundle itself.
    Kept(PathBuf),
}

/// Removes the bundle `bundle`, or, while `in_use` says a process runs from it, moves it into
/// `browser/kept/`, named `label` and a random part. `bundle` is on the volume `browser` is on,
/// as staging needs it to be, so the move is a rename and the processes keep their files. One to
/// remove goes there first too, where it can: a removal cut short then leaves no part of it in
/// its place, which no note could name, and [`sweep`] removes the rest.
///
/// # Errors
///
/// If it could be neither removed nor moved; the bundle is then where it was, or, past a
/// removal begun, what is left of it.
pub(super) fn remove_or_keep(
    browser: &Path,
    bundle: &Path,
    label: &str,
    in_use: InUse<'_>,
) -> io::Result<Done> {
    if in_use(bundle).unwrap_or(true) {
        return keep(browser, bundle, label).map(Done::Kept);
    }
    match keep(browser, bundle, label) {
        Ok(at) => {
            let _ = remove_tree(at.parent().unwrap_or(&at));
        }
        Err(_) => remove_tree(bundle)?,
    }
    Ok(Done::Removed)
}

/// Moves `bundle` into a new directory of `browser/kept/`, private, named `label` and a random
/// part; gives where it is now.
fn keep(browser: &Path, bundle: &Path, label: &str) -> io::Result<PathBuf> {
    let kept = browser.join(KEPT);
    match fs::DirBuilder::new().mode(0o700).create(&kept) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let dir = kept.join(format!("{label}-{}", random_name()?));
    fs::DirBuilder::new().mode(0o700).create(&dir)?;
    let to = dir.join("oso.app");
    if let Err(e) = fs::rename(bundle, &to) {
        let _ = fs::remove_dir(&dir);
        return Err(e);
    }
    Ok(to)
}

/// Removes each entry of `browser/kept/` no process runs from, as `in_use` says, and one a
/// half-made keep left; a link is removed, never followed. Gives the entries removed and those
/// kept, by name.
pub(super) fn sweep(browser: &Path, in_use: InUse<'_>) -> Swept {
    let mut swept = Swept::default();
    let Ok(list) = fs::read_dir(browser.join(KEPT)) else {
        return swept;
    };
    for item in list.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let path = item.path();
        let is_dir = fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir());
        let used = is_dir && in_use(&path).unwrap_or(true);
        if used {
            swept.kept.push(name);
            continue;
        }
        let removed = if is_dir {
            remove_tree(&path)
        } else {
            fs::remove_file(&path)
        };
        if removed.is_ok() {
            swept.removed.push(name);
        }
    }
    swept.removed.sort();
    swept.kept.sort();
    swept
}

/// What [`sweep`] did, by the entries' names.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Swept {
    pub(super) removed: Vec<String>,
    pub(super) kept: Vec<String>,
}

/// What the bundle `bundle` holds, to name it by when kept: `dist-N` for a dist, `cef-<version>`
/// for a build with a CEF of oso's install, `oso` otherwise.
pub(super) fn built(bundle: &Path) -> String {
    if let Some(n) = dist_number(bundle) {
        format!("dist-{n}")
    } else if let Some(version) = installed_version(bundle) {
        format!("cef-{version}")
    } else {
        "oso".to_owned()
    }
}

/// The label of a kept entry's name: what it was, without the random part.
pub(super) fn label(name: &str) -> &str {
    name.rsplit_once('-').map_or(name, |(label, _)| label)
}

#[cfg(test)]
#[path = "aside_tests.rs"]
pub(super) mod tests;
