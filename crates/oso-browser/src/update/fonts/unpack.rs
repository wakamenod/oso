//! Taking a font package out of its archive (ADR 0377, "Unpacking and checking"): `/usr/bin/tar`
//! extracts the archive's one directory, bounded in time and size, then everything in it must be
//! expected: the four fonts with their sizes and SHA-256, the README and licence texts, files
//! with one name and directories, no link and nothing else.
//!
//! Must not depend on: the fetching or the fonts folder.

use std::fs;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::signature;

use super::packages::Package;
use crate::fetching::{Ended, TAR, hex, run, tar_arguments};

/// The text that says what the fonts were made from.
pub(super) const README: &str = "README.txt";
/// The directory of licence texts.
pub(super) const LICENSES: &str = "licenses";

/// The most bytes of texts in an archive, and the most of them: the seven of 2026-12 have some
/// 60 KB in 17 files.
const MOST_TEXT: u64 = 2 << 20;
const MOST_TEXTS: usize = 200;
/// How deep the licence texts may lie.
const MOST_DEPTH: usize = 3;
/// How long tar may take: the largest archive takes some seconds.
const MOST_TIME: Duration = Duration::from_secs(300);

/// Extracts `package` from `archive` into `into`, a new empty directory, and checks it. Gives the
/// directory that holds it.
///
/// # Errors
///
/// Why not, in words for the person.
pub(super) fn unpack(archive: &Path, package: &Package, into: &Path) -> Result<PathBuf, String> {
    let args = tar_arguments(archive, into, false, Some(package.folder));
    let most = package.installed_size().saturating_add(MOST_TEXT);
    match run(TAR, &args, into, into, most, MOST_TIME)? {
        Ended::Exited(0) => {}
        Ended::Exited(code) => return Err(format!("tar could not extract the fonts (tar {code})")),
        Ended::Signalled => return Err("tar was ended by a signal".to_owned()),
        Ended::TooLong => return Err("tar took too long".to_owned()),
        Ended::TooLarge => return Err("the archive holds more than it should".to_owned()),
    }
    let root = into.join(package.folder);
    check(&root, package)?;
    Ok(root)
}

/// Checks that `root` holds `package` and nothing else.
fn check(root: &Path, package: &Package) -> Result<(), String> {
    let mut texts = Texts::default();
    let mut fonts = 0;
    for (name, path, meta) in entries(root)? {
        if let Some(font) = package.fonts.iter().find(|font| font.file == name) {
            plain(&name, &meta)?;
            if meta.len() != font.size {
                return Err(format!(
                    "{name} holds {} bytes, not {}",
                    meta.len(),
                    font.size
                ));
            }
            let sum = signature::file_sha256(&path)
                .map_err(|e| format!("{name} could not be read: {e}"))?;
            if hex(&sum) != font.sha256 {
                return Err(format!("{name}'s SHA-256 is not the one this oso expects"));
            }
            fonts += 1;
        } else if name == README {
            texts.add(&name, &meta)?;
        } else if name == LICENSES && meta.is_dir() {
            texts.walk(&path, 1)?;
        } else {
            return Err(unexpected(&name));
        }
    }
    if fonts != package.fonts.len() {
        return Err("the archive does not hold the four fonts".to_owned());
    }
    // Both are kept beside the fonts' record, so both must be there.
    let there = |name: &str| fs::symlink_metadata(root.join(name)).is_ok();
    if there(README) && there(LICENSES) {
        Ok(())
    } else {
        Err("the archive does not hold its README and licences".to_owned())
    }
}

/// The texts met so far.
#[derive(Default)]
struct Texts {
    count: usize,
    bytes: u64,
}

impl Texts {
    /// Counts the text `name`: a plain `.txt` file, within the bounds.
    fn add(&mut self, name: &str, meta: &fs::Metadata) -> Result<(), String> {
        plain(name, meta)?;
        if Path::new(name).extension().is_none_or(|e| e != "txt") {
            return Err(unexpected(name));
        }
        self.count += 1;
        self.bytes = self.bytes.saturating_add(meta.len());
        if self.count > MOST_TEXTS || self.bytes > MOST_TEXT {
            return Err("the archive holds too many texts".to_owned());
        }
        Ok(())
    }

    /// Counts every text under `dir`, `depth` below the package's directory.
    fn walk(&mut self, dir: &Path, depth: usize) -> Result<(), String> {
        if depth > MOST_DEPTH {
            return Err("the archive is nested too deep".to_owned());
        }
        for (name, path, meta) in entries(dir)? {
            if meta.is_dir() {
                self.walk(&path, depth + 1)?;
            } else {
                self.add(&name, &meta)?;
            }
        }
        Ok(())
    }
}

/// The entries of `dir`, each with its name, path and what it is, no link followed.
fn entries(dir: &Path) -> Result<Vec<(String, PathBuf, fs::Metadata)>, String> {
    let unreadable = |e: std::io::Error| format!("the unpacked fonts could not be read: {e}");
    let meta = fs::symlink_metadata(dir).map_err(unreadable)?;
    if !meta.is_dir() {
        return Err("the archive does not hold the fonts' directory".to_owned());
    }
    let mut found = Vec::new();
    for item in fs::read_dir(dir).map_err(unreadable)? {
        let item = item.map_err(unreadable)?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|name| unexpected(&name.to_string_lossy()))?;
        let path = item.path();
        let meta = fs::symlink_metadata(&path).map_err(unreadable)?;
        found.push((name, path, meta));
        if found.len() > MOST_TEXTS {
            return Err("the archive holds too many files".to_owned());
        }
    }
    Ok(found)
}

/// Whether `meta` is a regular file with one name.
fn plain(name: &str, meta: &fs::Metadata) -> Result<(), String> {
    if meta.is_file() && meta.nlink() == 1 {
        Ok(())
    } else {
        Err(unexpected(name))
    }
}

/// The archive's names, as text that cannot move or hide what is shown after it.
fn unexpected(name: &str) -> String {
    format!(
        "the archive holds something unexpected: {}",
        name.escape_debug()
    )
}
