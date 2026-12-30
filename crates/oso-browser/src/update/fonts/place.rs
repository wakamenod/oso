//! Putting a package's four fonts into the person's fonts folder (ADR 0377, "Installing"): each
//! is copied under a temporary name that no program reads as a font, then all are renamed to
//! their own names, never over a file that is there. If one fails, those this run placed go
//! again. A record in `browser/font-install`, written before the first copy, names the family
//! and the temporary names, so that after a crash exactly those files are removed, and none is
//! ever looked for by a pattern. A family that a crash left in part keeps its entry there,
//! whatever is installed meanwhile, until its own install ends well.
//!
//! Must not depend on: the fetching or the archive; the fonts it is given are checked.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

use oso_platform::file_meta::{self, Directory, EntryKind};
use oso_platform::privacy;
use oso_platform::signature::Sha256;

use super::packages::{Font, Package};
use crate::fetching::{hex, random_name};

/// The record of the installs that have not ended, in `browser/`.
const RECORD: &str = "font-install";
/// Its first line.
const HEAD: &str = "oso-font-install 1";
/// The most of it read: some 60 families.
const RECORD_LIMIT: u64 = 16_384;
/// What a temporary name is made of: 32 hex digits between them. It ends as no font does, so
/// that macOS does not register half a file.
const TEMPORARY: (&str, &str) = (".oso-font-", ".part");

/// How placing ended, when nothing failed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Placed {
    /// All four fonts are there.
    All,
    /// The person stopped it, and none this run placed is left.
    Stopped,
}

/// The person's fonts folder, open, so that a folder put in its place later changes nothing.
#[derive(Debug)]
pub(super) struct Folder {
    dir: Directory,
    path: PathBuf,
}

impl Folder {
    /// The fonts folder at `path`, made private if missing. What it is, or leads to as a link,
    /// must be the person's own.
    pub(super) fn open(path: &Path) -> Result<Self, String> {
        let failed = |e: io::Error| format!("{} cannot be used: {e}", path.display());
        match fs::DirBuilder::new().mode(0o700).create(path) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(failed(e)),
            _ => {}
        }
        let dir = Directory::open(path).map_err(failed)?;
        if !privacy::is_this_users(&dir.metadata().map_err(failed)?) {
            return Err(format!(
                "{} is, or leads to, another user's folder",
                path.display()
            ));
        }
        Ok(Self {
            dir,
            path: path.to_path_buf(),
        })
    }

    /// Whether twice the fonts of `package` fit, so that the disk is not filled by them.
    pub(super) fn check_free(&self, package: &Package) -> Result<(), String> {
        let free = file_meta::free_space(&self.path)
            .map_err(|e| format!("{} cannot be used: {e}", self.path.display()))?;
        let needed = package.installed_size().saturating_mul(2);
        if free < needed {
            return Err(format!(
                "too little space: {} MB free, and {} MB needed",
                free / 1_000_000,
                needed.div_ceil(1_000_000)
            ));
        }
        Ok(())
    }

    /// Whether each font of `package` is there already, with its own bytes.
    ///
    /// # Errors
    ///
    /// If one's name is taken by anything else, which oso never overwrites.
    pub(super) fn check_names(&self, package: &Package) -> Result<[bool; 4], String> {
        let mut there = [false; 4];
        for (there, font) in there.iter_mut().zip(&package.fonts) {
            *there = match self.holds(font) {
                Ok(there) => there,
                Err(Taken::Other) => {
                    return Err(format!(
                        "{} is there already, with other contents; oso does not overwrite it",
                        self.path.join(font.file).display()
                    ));
                }
                Err(Taken::Unread(e)) => {
                    return Err(format!(
                        "{} could not be read: {e}",
                        self.path.join(font.file).display()
                    ));
                }
            };
        }
        Ok(there)
    }

    /// Whether `font` is there with its own bytes: false if nothing has its name.
    fn holds(&self, font: &Font) -> Result<bool, Taken> {
        let (mut file, meta) = match self.dir.open_file(OsStr::new(font.file)) {
            Ok(Some(opened)) => opened,
            Ok(None) => return Err(Taken::Other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(Taken::Unread(e)),
        };
        if meta.len() != font.size {
            return Err(Taken::Other);
        }
        let mut hasher = Sha256::new();
        let mut chunk = vec![0_u8; 1 << 20];
        loop {
            match file.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => hasher.update(&chunk[..read]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Taken::Unread(e)),
            }
        }
        if hex(&hasher.finish()) == font.sha256 {
            Ok(true)
        } else {
            Err(Taken::Other)
        }
    }

    /// Whether some of the fonts of `package` are there with their own bytes, and not all.
    fn holds_part_of(&self, package: &Package) -> bool {
        let whole = |font| matches!(self.holds(font), Ok(true));
        let there = package.fonts.iter().filter(|font| whole(font)).count();
        there > 0 && there < package.fonts.len()
    }

    /// Puts the four fonts of `package`, checked in `unpacked`, into the folder: all of them,
    /// or none if one fails or `stop` says so. One that is there already with the same bytes
    /// is done, and is never removed. `browser` holds the record, whose entries for other
    /// families stay as they are.
    pub(super) fn place(
        &self,
        browser: &Path,
        package: &Package,
        unpacked: &Path,
        stop: &dyn Fn() -> bool,
    ) -> Result<Placed, String> {
        let there = self.check_names(package)?;
        // Fonts of an install a crash cut short stay, whatever comes of this one.
        let (own, others): (Vec<_>, Vec<_>) = read_record(browser)?
            .into_iter()
            .partition(|entry| entry.folder == package.folder);
        let unfinished = !own.is_empty();
        let entry = Entry::new(package.folder)
            .map_err(|e| format!("a temporary name could not be made: {e}"))?;
        write_record(browser, others.iter().chain([&entry]))
            .map_err(|e| format!("oso's state directory cannot be used: {e}"))?;
        let mut run = Run {
            folder: self,
            temporary: Vec::new(),
            placed: Vec::new(),
        };
        let wanted = package.fonts.iter().zip(&entry.names).zip(there);
        let wanted: Vec<_> = wanted
            .filter(|(_, there)| !there)
            .map(|(font, _)| font)
            .collect();
        let ended = run.all(&wanted, unpacked, stop);
        let clean = match ended {
            Ok(Placed::All) => true,
            _ => run.undo() && !unfinished,
        };
        if clean && let Err(e) = write_record(browser, &others) {
            log::warn!("a font's install could not be taken out of the record: {e}");
        }
        ended
    }
}

/// Why a font's name cannot be used.
enum Taken {
    /// Something else has it.
    Other,
    /// What has it could not be read.
    Unread(io::Error),
}

/// What one install has made so far, so that it can be taken away again.
struct Run<'a> {
    folder: &'a Folder,
    /// The temporary names in use.
    temporary: Vec<&'a str>,
    /// The fonts placed: each name, and the device and inode of the file this run made.
    placed: Vec<(&'static str, (u64, u64))>,
}

impl<'a> Run<'a> {
    /// Copies every font of `wanted` from `unpacked`, then renames them all.
    fn all(
        &mut self,
        wanted: &[(&Font, &'a String)],
        unpacked: &Path,
        stop: &dyn Fn() -> bool,
    ) -> Result<Placed, String> {
        let mut made = Vec::new();
        for (font, temporary) in wanted {
            if stop() {
                return Ok(Placed::Stopped);
            }
            let id = self
                .copy(&unpacked.join(font.file), temporary)
                .map_err(|e| self.failed(font, &e))?;
            made.push(id);
        }
        if stop() {
            return Ok(Placed::Stopped);
        }
        let dir = &self.folder.dir;
        for ((font, temporary), id) in wanted.iter().zip(made) {
            dir.rename_to(OsStr::new(temporary), dir, OsStr::new(font.file), false)
                .map_err(|e| self.failed(font, &e))?;
            self.placed.push((font.file, id));
        }
        Ok(Placed::All)
    }

    /// Copies `from` to the new file `temporary` and writes it through to the disk: its device
    /// and inode.
    fn copy(&mut self, from: &Path, temporary: &'a str) -> io::Result<(u64, u64)> {
        let mut from = fs::File::open(from)?;
        let mut to = self.folder.dir.create_file(OsStr::new(temporary), 0o644)?;
        self.temporary.push(temporary);
        io::copy(&mut from, &mut to)?;
        to.sync_all()?;
        let meta = to.metadata()?;
        Ok((meta.dev(), meta.ino()))
    }

    /// Why `font` could not be placed, in words for the person.
    fn failed(&self, font: &Font, e: &io::Error) -> String {
        let at = self.folder.path.join(font.file);
        if e.kind() == io::ErrorKind::AlreadyExists {
            format!(
                "{} came while the font was installed; oso does not overwrite it",
                at.display()
            )
        } else {
            format!("{} could not be written: {e}", at.display())
        }
    }

    /// Takes away what this run made: whether all of it is gone. A file that has a font's name
    /// but is not the one this run placed stays.
    fn undo(&mut self) -> bool {
        let dir = &self.folder.dir;
        let mut gone = true;
        for (name, id) in self.placed.drain(..) {
            let name = OsStr::new(name);
            let ours = match dir.open_file(name) {
                Ok(Some((_, meta))) => (meta.dev(), meta.ino()) == id,
                Ok(None) => false,
                Err(e) => {
                    gone &= e.kind() == io::ErrorKind::NotFound;
                    false
                }
            };
            if ours {
                gone &= removed(dir, name);
            }
        }
        for name in self.temporary.drain(..) {
            gone &= removed(dir, OsStr::new(name));
        }
        gone
    }
}

/// Removes the entry `name` of `dir`: whether nothing has that name now.
fn removed(dir: &Directory, name: &OsStr) -> bool {
    match dir.remove(name) {
        Ok(()) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// An install that has not ended, in the record: which package, by its archive's directory, and
/// the temporary names.
#[derive(Debug, PartialEq, Eq)]
struct Entry {
    folder: String,
    names: Vec<String>,
}

impl Entry {
    /// For the package whose archive's directory is `folder`, with four new names.
    fn new(folder: &str) -> io::Result<Self> {
        let (start, end) = TEMPORARY;
        let names = (0..4)
            .map(|_| Ok(format!("{start}{}{}{end}", random_name()?, random_name()?)))
            .collect::<io::Result<_>>()?;
        Ok(Self {
            folder: folder.to_owned(),
            names,
        })
    }
}

/// The entries `text` holds, if it is as oso writes it: every name a temporary one, so nothing
/// else can be removed by it.
fn parse(text: &str) -> Option<Vec<Entry>> {
    let lines: Vec<&str> = text.strip_suffix('\n')?.split('\n').collect();
    let (&head, lines) = lines.split_first()?;
    if head != HEAD || lines.is_empty() || lines.len() % 5 != 0 {
        return None;
    }
    lines
        .chunks_exact(5)
        .map(|entry| {
            let (folder, names) = entry.split_first()?;
            (names.iter().all(|name| is_temporary(name))).then(|| Entry {
                folder: (*folder).to_owned(),
                names: names.iter().map(|&name| name.to_owned()).collect(),
            })
        })
        .collect()
}

/// Whether `name` has the form of a temporary name.
fn is_temporary(name: &str) -> bool {
    name.strip_prefix(TEMPORARY.0)
        .and_then(|rest| rest.strip_suffix(TEMPORARY.1))
        .is_some_and(|digits| {
            digits.len() == 32
                && digits
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Whether `browser` holds the record of an install that has not ended.
pub(super) fn has_record(browser: &Path) -> bool {
    fs::symlink_metadata(browser.join(RECORD)).is_ok()
}

/// The entries of the record in `browser`: none if there is no record.
fn read_record(browser: &Path) -> Result<Vec<Entry>, String> {
    let path = browser.join(RECORD);
    let mut text = String::new();
    let read =
        fs::File::open(&path).and_then(|file| file.take(RECORD_LIMIT).read_to_string(&mut text));
    match read {
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{} could not be read: {e}", path.display())),
    }
    parse(&text).ok_or_else(|| format!("{} is not as oso writes it", path.display()))
}

/// Writes `entries` as the record in `browser`, whole or not at all, through to the disk; with
/// no entry, removes it.
fn write_record<'a>(
    browser: &Path,
    entries: impl IntoIterator<Item = &'a Entry>,
) -> io::Result<()> {
    let mut text = String::new();
    for entry in entries {
        text.push_str(&format!("{}\n{}\n", entry.folder, entry.names.join("\n")));
    }
    let path = browser.join(RECORD);
    if text.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let new = browser.join(format!("{RECORD}.new"));
    let mut file = fs::OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(format!("{HEAD}\n{text}").as_bytes())?;
    file.sync_all()?;
    fs::rename(&new, path)
}

/// Cleans up after installs a crash cut short, as the record in `browser` says: removes the
/// regular files of exactly its names from the fonts folder at `path`. Gives the families of
/// `packages` that are there in part, whose entries stay until an install of theirs ends well.
pub(super) fn recover(
    browser: &Path,
    path: &Path,
    packages: &[Package],
) -> Result<Vec<&'static str>, String> {
    let entries = read_record(browser)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let failed = |e: io::Error| format!("{} cannot be used: {e}", path.display());
    let (mut kept, mut unfinished) = (Vec::new(), Vec::new());
    match Directory::open(path) {
        Ok(dir) => {
            for name in entries.iter().flat_map(|entry| &entry.names) {
                let name = OsStr::new(name);
                match dir.kind_of(name) {
                    Ok(EntryKind::File) => dir.remove(name).map_err(failed)?,
                    // Something else has the name: not what oso made.
                    Ok(_) => {}
                    Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                    Err(e) => return Err(failed(e)),
                }
            }
            let folder = Folder {
                dir,
                path: path.to_path_buf(),
            };
            for entry in &entries {
                let package = packages.iter().find(|p| p.folder == entry.folder);
                if let Some(package) = package.filter(|package| folder.holds_part_of(package)) {
                    unfinished.push(package.family);
                    kept.push(entry);
                }
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(failed(e)),
    }
    if kept.len() < entries.len() {
        write_record(browser, kept)
            .map_err(|e| format!("oso's state directory cannot be used: {e}"))?;
    }
    Ok(unfinished)
}

#[cfg(test)]
#[path = "place_tests.rs"]
mod tests;
