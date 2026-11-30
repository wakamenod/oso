//! Taking CEF's framework out of a verified tarball (ADR 0206, "Fetching and verifying"):
//! `/usr/bin/tar`, started through `oso-platform::process`, extracts that one directory and
//! nothing else, bounded in time and size, then a walk refuses anything but directories, files
//! with one name and links that stay inside the framework, past bounds on the count and the
//! size. tar's own messages are not kept: they would quote the archive's names.
//!
//! Must not depend on: `list`, `fetch` or `store`; callers give the distribution's name.

use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use super::FRAMEWORK;
use super::run::{Ended, run};

/// The one tar the updater starts: the system's bsdtar, which refuses absolute names, `..`
/// and extracting through a link unless asked otherwise (`-P`), never one on `PATH`.
const TAR: &str = "/usr/bin/tar";

/// At most this many entries in the framework: 158's has 233 files.
const MOST_ENTRIES: usize = 20_000;

/// At most this many bytes in the framework, and in what tar writes: 158's has 355 MB.
const MOST_BYTES: u64 = 2 << 30;

/// At most this deep.
const MOST_DEPTH: usize = 32;

/// How long tar may take: 158's framework takes a few seconds.
const MOST_TIME: Duration = Duration::from_secs(600);

/// Extracts the framework of the distribution `distribution` (`cef_binary_<version>_…`) from
/// `tarball` into `into`, a new empty directory, and checks it. Gives where the framework is.
///
/// # Errors
///
/// Why not, in words for the person.
pub(super) fn unpack(tarball: &Path, distribution: &str, into: &Path) -> Result<PathBuf, String> {
    let member = format!("{distribution}/Release/{FRAMEWORK}");
    let args = arguments(tarball, into, &member);
    match run(TAR, &args, into, into, MOST_BYTES, MOST_TIME)? {
        Ended::Exited(0) => {}
        Ended::Exited(code) => {
            return Err(format!(
                "tar could not extract the framework alone and safely (tar {code})"
            ));
        }
        Ended::Signalled => return Err("tar was ended by a signal".to_owned()),
        Ended::TooLong => return Err("tar took too long".to_owned()),
        Ended::TooLarge => return Err("the framework is too large".to_owned()),
    }
    let framework = into.join(&member);
    check(&framework)?;
    Ok(framework)
}

/// tar's arguments: extract `member` only, with this user as owner, the modes masked, and no
/// extended attributes, access lists, file flags or Mac metadata from the archive.
fn arguments(tarball: &Path, into: &Path, member: &str) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec!["-x".into(), "-j".into(), "-f".into(), tarball.into()];
    args.push("-C".into());
    args.push(into.into());
    for flag in [
        "--no-same-owner",
        "--no-same-permissions",
        "--no-xattrs",
        "--no-acls",
        "--no-fflags",
        "--no-mac-metadata",
        "--",
    ] {
        args.push(flag.into());
    }
    args.push(member.into());
    args
}

/// Checks the framework at `root`: a real directory, holding only directories its owner may
/// change, files with one name, and relative links whose target stays inside it, within the
/// bounds above.
pub(super) fn check(root: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(root)
        .map_err(|e| format!("the tarball holds no framework for this version: {e}"))?;
    if !meta.is_dir() {
        return Err("the framework in the tarball is not a directory".to_owned());
    }
    let mut entries = 0;
    let mut bytes = 0_u64;
    let mut pending = vec![(root.to_path_buf(), 0)];
    while let Some((dir, depth)) = pending.pop() {
        if depth > MOST_DEPTH {
            return Err("the framework is nested too deep".to_owned());
        }
        let list =
            fs::read_dir(&dir).map_err(|e| format!("the framework could not be read: {e}"))?;
        for item in list {
            let item = item.map_err(|e| format!("the framework could not be read: {e}"))?;
            let path = item.path();
            entries += 1;
            if entries > MOST_ENTRIES {
                return Err("the framework holds too many files".to_owned());
            }
            let meta = fs::symlink_metadata(&path)
                .map_err(|e| format!("the framework could not be read: {e}"))?;
            // The archive's names, as text that cannot move or hide what is shown after it.
            let shown = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .display()
                .to_string()
                .escape_debug()
                .to_string();
            if meta.is_dir() {
                if meta.permissions().mode() & 0o700 != 0o700 {
                    return Err(format!(
                        "{shown} in the framework cannot be changed by its owner"
                    ));
                }
                pending.push((path, depth + 1));
            } else if meta.is_file() {
                if meta.nlink() != 1 {
                    return Err(format!("{shown} in the framework has another name"));
                }
                bytes = bytes.saturating_add(meta.len());
                if bytes > MOST_BYTES {
                    return Err("the framework is too large".to_owned());
                }
            } else if meta.file_type().is_symlink() {
                let target = fs::read_link(&path)
                    .map_err(|e| format!("the framework could not be read: {e}"))?;
                if !stays_inside(root, &path, &target) {
                    return Err(format!("{shown} in the framework links outside it"));
                }
            } else {
                return Err(format!("{shown} in the framework is not a file"));
            }
        }
    }
    Ok(())
}

/// Whether a link at `link`, inside `root`, to `target` names something inside `root`:
/// relative, its `..` steps all first, never climbing above `root`. The walk reached `link`'s
/// directory through real directories, so those steps climb as written; the names after them
/// may pass through links, each of which is checked the same way. A `..` after a name could
/// climb out of where a link led, so it is refused.
fn stays_inside(root: &Path, link: &Path, target: &Path) -> bool {
    let Ok(from) = link.parent().unwrap_or(root).strip_prefix(root) else {
        return false;
    };
    let mut depth = from.components().count();
    let mut named = false;
    for component in target.components() {
        match component {
            Component::Normal(_) => named = true,
            Component::CurDir => {}
            Component::ParentDir if depth > 0 && !named => depth -= 1,
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    named
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::stays_inside;

    #[test]
    fn a_link_stays_inside_only_by_relative_steps_that_never_climb_out() {
        let root = Path::new("/w/F.framework");
        let link = root.join("Versions/Current");
        assert!(stays_inside(root, &link, Path::new("A")));
        assert!(stays_inside(
            root,
            &root.join("Libraries"),
            Path::new("Versions/Current/Libraries")
        ));
        assert!(stays_inside(root, &link, Path::new("../Versions/./A")));
        assert!(!stays_inside(root, &link, Path::new("A/../B")));
        assert!(!stays_inside(root, &link, Path::new("..")));
        assert!(!stays_inside(root, &link, Path::new("../../x")));
        assert!(!stays_inside(root, &link, Path::new("../../F.framework/A")));
        assert!(!stays_inside(root, &link, Path::new("/etc/passwd")));
        assert!(!stays_inside(root, &root.join("a"), Path::new("..")));
    }
}
