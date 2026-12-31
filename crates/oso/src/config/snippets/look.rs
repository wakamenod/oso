//! Finding a person's snippets' files and reading those that changed (ADR 0383), on the
//! configuration's thread, with `config.toml`'s checks.
//!
//! Must not depend on: `app` or `dispatch`; it says what is in force and what was wrong.
//!
//! - Once a second only the folders' stamps are looked at: a file added, removed, renamed or saved
//!   by putting another in its place changes its folder's. One written in place does not, so every
//!   file's stamp is looked at when a look is asked for, and every tenth time.
//! - Only a file whose stamp changed is read. One with a mistake keeps what it gave before.
//! - A second change within one step of the clock that gives the stamps leaves the same stamp, 16 ms on
//!   Windows and up to 2 s on some disks. So what changed just before a look counts as changed at the
//!   next one too.
//! - A problem is said once, until it is gone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use oso_core::buffer::Mode;
use oso_platform::privacy::{self, Writers};

use super::super::checked::{Unread, read_within};
use super::super::watch::{Seen, look};
use super::{OwnSnippet, OwnSnippets, SnippetsReport, WORD_MAX, Wrong, mode_named, snippet_of};

/// The folder's name, beside `config.toml`.
const FOLDER: &str = "snippets";

/// The most files read, the largest one, and the most bytes in all.
const FILES_MAX: usize = 2000;
const FILE_BYTES_MAX: u64 = 16 << 10;
const BYTES_MAX: usize = 4 << 20;

/// Every how many looks each file is looked at though no folder changed.
const EACH: u32 = 10;

/// How long before a look a change is one that another may have followed with the same stamp: more than
/// the longest step of a file system's clock.
const SETTLES: Duration = Duration::from_secs(3);

/// What a file or folder was at a look, and whether any later change gives it another stamp.
struct Looked {
    seen: Seen,
    settled: bool,
}

impl Looked {
    fn at(path: &Path) -> Self {
        // Before the look, so that what changes during it is after it.
        let now = SystemTime::now();
        let seen = look(path);
        let settled = match &seen {
            Seen::Stamp(stamp) => {
                let apart = now.duration_since(stamp.modified);
                apart.unwrap_or_else(|ahead| ahead.duration()) > SETTLES
            }
            Seen::Missing | Seen::Unknown(_) => true,
        };
        Self { seen, settled }
    }

    /// Whether `path` is surely as it was then.
    fn is_still(&self, path: &Path) -> bool {
        self.settled && look(path) == self.seen
    }
}

/// A file as it was last looked at: its stamp, what it gives, and its bytes.
struct Kept {
    looked: Looked,
    gives: Option<Arc<OwnSnippet>>,
    bytes: usize,
    wrong: Option<String>,
}

/// The folder, and what the thread last saw and said of it.
pub(in crate::config) struct SnippetsWatch {
    folder: PathBuf,
    /// The folders' stamps: the folder's own, and those in it.
    folders: Vec<(PathBuf, Looked)>,
    /// The files by their names as said, `rust/tfn`.
    files: BTreeMap<String, Kept>,
    said: BTreeSet<String>,
    given: OwnSnippets,
    looks: u32,
}

impl SnippetsWatch {
    /// Watches the snippets beside `config_file`.
    pub(in crate::config) fn beside(config_file: &Path) -> Option<Self> {
        Some(Self {
            folder: config_file.parent()?.join(FOLDER),
            folders: Vec::new(),
            files: BTreeMap::new(),
            said: BTreeSet::new(),
            given: OwnSnippets::default(),
            looks: 0,
        })
    }

    /// Looks at the folders, and at each file if one changed, `asked`, or it is time. `None` if there
    /// is nothing new to say.
    pub(in crate::config) fn look(&mut self, asked: bool) -> Option<SnippetsReport> {
        self.looks = (self.looks + 1) % EACH;
        let still = !self.folders.is_empty()
            && (self.folders.iter()).all(|(folder, looked)| looked.is_still(folder));
        if still && !asked && self.looks != 0 {
            return None;
        }
        let mut wrong = BTreeSet::new();
        self.read_changed(&mut wrong);
        let notes: Vec<String> = wrong.difference(&self.said).cloned().collect();
        self.said = wrong;
        let gives: Vec<Arc<OwnSnippet>> = (self.files.values())
            .filter_map(|kept| kept.gives.clone())
            .collect();
        let given = OwnSnippets(gives.into());
        let same = given == self.given;
        self.given = given;
        (!same || !notes.is_empty()).then(|| SnippetsReport {
            snippets: self.given.clone(),
            notes,
        })
    }

    /// Lists the files and reads those that changed, with what is wrong with them now.
    fn read_changed(&mut self, wrong: &mut BTreeSet<String>) {
        // Before the lists, so that what changes meanwhile is seen at the next look.
        let mut folders = vec![(self.folder.clone(), Looked::at(&self.folder))];
        let mut found: Vec<(String, PathBuf, Option<Mode>)> = Vec::new();
        for (name, path) in entries(&self.folder, FOLDER, wrong) {
            let is_folder = fs::metadata(&path).is_ok_and(|metadata| metadata.is_dir());
            if !is_folder {
                found.extend(is_a_word(&name, FOLDER, wrong).then_some((name, path, None)));
                continue;
            }
            let shown = format!("{FOLDER}/{}", said_name(&name));
            let Some(mode) = mode_named(&name) else {
                if !passed_over(&name) {
                    wrong.insert(format!("{shown}: left out, as it names no language"));
                }
                continue;
            };
            folders.push((path.clone(), Looked::at(&path)));
            for (file, path) in entries(&path, &shown, wrong) {
                if is_a_word(&file, &shown, wrong) {
                    found.push((format!("{name}/{file}"), path, Some(mode)));
                }
            }
        }
        self.folders = folders;
        found.sort_by(|a, b| a.0.cmp(&b.0));
        if found.len() > FILES_MAX {
            wrong.insert(format!(
                "{FOLDER}: only the first {FILES_MAX} files are read, by their names"
            ));
            found.truncate(FILES_MAX);
        }
        let mut before = std::mem::take(&mut self.files);
        let mut bytes = 0;
        for (name, path, mode) in found {
            let kept = match before.remove(&name) {
                Some(kept) if kept.looked.is_still(&path) => kept,
                old => {
                    let looked = Looked::at(&path);
                    let gave = old.and_then(|old| old.gives);
                    read_one(&name, &path, mode, (looked, gave))
                }
            };
            bytes += kept.bytes;
            if bytes > BYTES_MAX {
                wrong.insert(format!(
                    "{FOLDER}: more than {} MiB, so {FOLDER}/{name} and those after it are left out",
                    BYTES_MAX >> 20
                ));
                break;
            }
            wrong.extend(kept.wrong.clone());
            self.files.insert(name, kept);
        }
    }
}

/// Reads the file `name` at `path`, which gave `before`: with a mistake in it, it goes on giving that.
fn read_one(
    name: &str,
    path: &Path,
    mode: Option<Mode>,
    (looked, before): (Looked, Option<Arc<OwnSnippet>>),
) -> Kept {
    let kept = |gives, bytes, wrong| Kept {
        looked,
        gives,
        bytes,
        wrong,
    };
    let text = match read_within(path, FILE_BYTES_MAX) {
        Ok((text, _)) => text,
        Err(Unread::Missing) => return kept(None, 0, None),
        // Someone else may have changed it: nothing of it stays.
        Err(Unread::Refused(why)) => {
            return kept(None, 0, Some(format!("{FOLDER}/{name} not read: {why}")));
        }
    };
    let word = name.rsplit('/').next().unwrap_or(name);
    match snippet_of(word, &text, mode) {
        Ok(own) => kept(Some(Arc::new(own)), text.len(), None),
        Err(Wrong(line, why)) => {
            let at = line.map_or_else(String::new, |line| format!(":{line}"));
            let stays = if before.is_some() {
                "; what it gave before stays"
            } else {
                ""
            };
            let wrong = format!("{FOLDER}/{name}{at}: {why}{stays}");
            kept(before, text.len(), Some(wrong))
        }
    }
}

/// What is in `folder`, said as `shown`, by name; nothing of one that every user may change.
fn entries(folder: &Path, shown: &str, wrong: &mut BTreeSet<String>) -> Vec<(String, PathBuf)> {
    match privacy::who_can_change(folder) {
        Ok(who) if who.file == Writers::Anyone || who.way == Writers::Anyone => {
            wrong.insert(format!(
                "{shown} not read: other users can change it, or the way to it"
            ));
            return Vec::new();
        }
        Ok(_) => {}
        // None is there, or it cannot be looked at, which its files would say.
        Err(_) => return Vec::new(),
    }
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    (entries.flatten())
        // Room to say that there are too many.
        .take(FILES_MAX + 1)
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, entry.path())
        })
        .collect()
}

/// Whether `name` can be a word; what is surely no snippet, as an editor's own files, says nothing.
fn is_a_word(name: &str, shown: &str, wrong: &mut BTreeSet<String>) -> bool {
    let word = !name.is_empty()
        && name.len() <= WORD_MAX
        && (name.bytes()).all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'));
    if !word && !passed_over(name) {
        wrong.insert(format!(
            "{shown}/{}: left out, as a snippet's file name takes letters, digits, _ and - only",
            said_name(name)
        ));
    }
    word
}

/// Hidden files, and the backups and locks editors keep beside a file.
fn passed_over(name: &str) -> bool {
    name.starts_with(['.', '#']) || name.ends_with('~')
}

/// `name` as a message says it: cut, with nothing that moves the cursor.
fn said_name(name: &str) -> String {
    name.chars()
        .take(WORD_MAX)
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

#[cfg(test)]
mod tests;
