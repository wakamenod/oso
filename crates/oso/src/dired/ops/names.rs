//! What `C-c C-c` does to the files of a listing whose names were edited (ADR 0134, "Editing
//! names"), as Emacs's `wdired-finish-edit`: each link pointed again, then each row renamed to
//! its new name, in an order that lets a name go to one another row leaves.
//!
//! Must not depend on: `app`, `dispatch`, `commands`, `lister` or winit. It runs on the
//! `oso-files` thread, from the directory as listed, as every operation does.
//!
//! - Everything is checked before anything changes: each row is still what it was listed as,
//!   a row pointed again is still a link, and each new name is a path below the directory
//!   listed, of plain parts, through directories and no link.
//! - What is at a new name already, and does not leave it, is found first and told: nothing is
//!   written over unless the person said yes to that path. A directory is never written over,
//!   nor written over anything.
//! - A link is pointed again with the words typed, relative or absolute, whether or not they
//!   lead anywhere, replacing the old link in one rename.
//! - Renames go one by one, each to a name no row still holds; when every one left is held, as
//!   in a swap, one goes to a temporary name first. Missing directories on the way are made.
//!   Across file systems a rename copies and removes, as `R`'s does.
//! - It stops at the first error and says how far it got; a row still at a temporary name is
//!   put back first.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Component, Path, PathBuf};

use oso_platform::file_meta::{Directory, EntryKind};

use super::{Existing, Outcome, Plan, Progress, as_listed, move_one, named, path_named};

/// What the editing asks of one row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Change {
    /// Its new path below the directory listed, as typed, if it is renamed.
    pub(crate) to: Option<PathBuf>,
    /// The words its link is to have, if it is pointed again.
    pub(crate) link: Option<PathBuf>,
}

/// The parts of `to`, if it is a path below the directory listed: plain names, at least one,
/// with no `.`, `..`, root or empty part.
pub(crate) fn parts(to: &Path) -> Option<Vec<OsString>> {
    let words = to.as_os_str().as_encoded_bytes();
    // `a//b` and `a/` have empty parts, which `components` would hide.
    if words.is_empty() || words.ends_with(b"/") || words.windows(2).any(|pair| pair == b"//") {
        return None;
    }
    let mut parts = Vec::new();
    for component in to.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_os_string()),
            _ => return None,
        }
    }
    // `components` drops a `.` within the path.
    let plain = words.split(|byte| *byte == b'/').all(|part| part != b".");
    (plain && !parts.is_empty()).then_some(parts)
}

/// One row's rename as it goes: the name it has now in the directory listed, which a temporary
/// one may have taken the place of, and where it goes.
struct Renaming {
    listed: OsString,
    now: OsString,
    parts: Vec<OsString>,
    kind: EntryKind,
}

impl Renaming {
    /// The name a row holds in the directory listed that this one goes to, if it goes there.
    fn goes_to_a_name(&self) -> Option<&OsStr> {
        match self.parts.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }
}

/// The directory `parts`, at least one, names below `from`, if all of it is there; an error if
/// a part is there and is no directory (a link among them).
fn below(from: &Directory, parts: &[OsString], directory: &Path) -> io::Result<Option<Directory>> {
    let mut at: Option<Directory> = None;
    let mut path = directory.to_path_buf();
    for part in parts {
        path.push(part);
        match at.as_ref().unwrap_or(from).open_directory(part) {
            Ok(Some(next)) => at = Some(next),
            Ok(None) => {
                return Err(io::Error::other(format!(
                    "{} is no directory",
                    path_named(&path)
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        }
    }
    Ok(at)
}

/// Runs a plan of [`Kind::Names`](super::Kind::Names): its rows' changes, in `plan.changes`.
pub(super) fn run(
    plan: &Plan,
    from: &Directory,
    progress: &mut Progress<'_>,
    outcome: &mut Outcome,
) -> io::Result<()> {
    let rows = plan.names.iter().zip(&plan.directories).zip(&plan.changes);
    let mut renamings = Vec::new();
    let mut links = Vec::new();
    for ((name, directory), change) in rows {
        let kind = as_listed(from, name, *directory)?;
        if let Some(link) = &change.link {
            if kind != EntryKind::Link {
                return Err(io::Error::other(format!(
                    "{} is no link now: g lists it again",
                    named(name)
                )));
            }
            links.push((name.clone(), link.clone()));
        }
        if let Some(to) = &change.to {
            let parts = parts(to).ok_or_else(|| {
                io::Error::other(format!("{} is not below this directory", path_named(to)))
            })?;
            renamings.push(Renaming {
                listed: name.clone(),
                now: name.clone(),
                parts,
                kind,
            });
        }
    }
    let existing = check_renamings(plan, from, &renamings)?;
    let allowed = plan.overwrite.as_deref().unwrap_or_default();
    let unanswered: Vec<Existing> = (existing.iter())
        .filter(|there| !allowed.contains(&there.path))
        .cloned()
        .collect();
    if !unanswered.is_empty() {
        outcome.existing = unanswered;
        return Ok(());
    }
    outcome.touched.push(plan.directory.clone());
    for renaming in &renamings {
        let mut place = plan.directory.clone();
        for part in &renaming.parts[..renaming.parts.len() - 1] {
            place.push(part);
            outcome.touched.push(place.clone());
        }
    }
    for (name, link) in &links {
        progress.check()?;
        if from.kind_of(name)? != EntryKind::Link {
            return Err(io::Error::other(format!(
                "{} is no link now: g lists it again",
                named(name)
            )));
        }
        from.make_link(name, link, true)?;
        outcome.done += 1;
        (progress.each)(outcome.done);
    }
    rename_all(plan, from, renamings, progress, outcome)
}

/// What is at each rename's new name that does not leave it, to ask about; an error for what may
/// not be written over, or a directory that would go inside itself.
fn check_renamings(
    plan: &Plan,
    from: &Directory,
    renamings: &[Renaming],
) -> io::Result<Vec<Existing>> {
    let leaving: Vec<&OsStr> = renamings.iter().map(|r| r.listed.as_os_str()).collect();
    let mut existing = Vec::new();
    for renaming in renamings {
        let directory = renaming.kind == EntryKind::Directory;
        let path = plan
            .directory
            .join(renaming.parts.iter().collect::<PathBuf>());
        if directory && renaming.parts.len() > 1 && renaming.parts[0] == renaming.listed {
            return Err(io::Error::other(format!(
                "{} would go inside itself",
                named(&renaming.listed)
            )));
        }
        if renaming.parts.len() > 1 && leaving.contains(&renaming.parts[0].as_os_str()) {
            return Err(io::Error::other(format!(
                "{} is renamed too: rename into it after this",
                named(&renaming.parts[0])
            )));
        }
        // A name another row leaves is free by the time this one goes there.
        if let Some(name) = renaming.goes_to_a_name()
            && leaving.contains(&name)
        {
            continue;
        }
        let (parents, last) = renaming.parts.split_at(renaming.parts.len() - 1);
        let opened = if parents.is_empty() {
            None
        } else {
            match below(from, parents, &plan.directory)? {
                Some(into) => Some(into),
                // Missing on the way: made, and nothing there.
                None => continue,
            }
        };
        match opened.as_ref().unwrap_or(from).kind_of(&last[0]) {
            Ok(there) => {
                if directory || there == EntryKind::Directory {
                    return Err(io::Error::other(format!(
                        "{} is there already, and a directory is not written over, nor written over anything",
                        path_named(&path)
                    )));
                }
                existing.push(Existing {
                    path,
                    directory: false,
                });
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(existing)
}

/// Renames each of `pending`, one to a name no other still holds first, and through a
/// temporary name when each is held; on an error, puts back what is at a temporary name.
fn rename_all(
    plan: &Plan,
    from: &Directory,
    mut pending: Vec<Renaming>,
    progress: &mut Progress<'_>,
    outcome: &mut Outcome,
) -> io::Result<()> {
    let mut temporaries = 0;
    while !pending.is_empty() {
        if let Err(error) = progress.check() {
            return Err(put_back(from, &pending, error));
        }
        let free = (0..pending.len()).find(|index| {
            let goes = pending[*index].goes_to_a_name();
            !(pending.iter().enumerate())
                .any(|(other, renaming)| other != *index && Some(renaming.now.as_os_str()) == goes)
        });
        let Some(index) = free else {
            // Each goes where another still is: one steps aside first.
            match step_aside(from, &pending[0].now, &mut temporaries) {
                Ok(aside) => pending[0].now = aside,
                Err(error) => return Err(put_back(from, &pending, error)),
            }
            continue;
        };
        let renaming = pending.remove(index);
        if let Err(error) = rename_one(plan, from, &renaming, progress, outcome) {
            pending.push(renaming);
            return Err(put_back(from, &pending, error));
        }
    }
    Ok(())
}

/// Moves `name` to a temporary name of its directory that nothing has, and gives that name.
fn step_aside(from: &Directory, name: &OsStr, count: &mut usize) -> io::Result<OsString> {
    loop {
        *count += 1;
        let aside = OsString::from(format!(".oso-rename-{}-{count}", std::process::id()));
        match from.rename_to(name, from, &aside, false) {
            Ok(()) => return Ok(aside),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists && *count < 100 => {}
            Err(error) => return Err(error),
        }
    }
}

/// `error`, once every row still at a temporary name has its own name back, or with the
/// temporary names said of those that could not.
fn put_back(from: &Directory, pending: &[Renaming], error: io::Error) -> io::Error {
    let left: Vec<String> = (pending.iter())
        .filter(|renaming| renaming.now != renaming.listed)
        .filter(|renaming| {
            from.rename_to(&renaming.now, from, &renaming.listed, false)
                .is_err()
        })
        .map(|renaming| format!("{} is at {}", named(&renaming.listed), named(&renaming.now)))
        .collect();
    if left.is_empty() {
        error
    } else {
        io::Error::other(format!("{error}; {}", left.join(", ")))
    }
}

/// Renames one row to its new path, making the directories on the way that are missing.
fn rename_one(
    plan: &Plan,
    from: &Directory,
    renaming: &Renaming,
    progress: &mut Progress<'_>,
    outcome: &mut Outcome,
) -> io::Result<()> {
    let (parents, last) = renaming.parts.split_at(renaming.parts.len() - 1);
    let mut into: Option<Directory> = None;
    let mut place = plan.directory.clone();
    for part in parents {
        place.push(part);
        let Some(next) = into.as_ref().unwrap_or(from).make_directory(part, 0o777)? else {
            return Err(io::Error::other(format!(
                "{} is no directory",
                path_named(&place)
            )));
        };
        into = Some(next);
    }
    let path = plan
        .directory
        .join(renaming.parts.iter().collect::<PathBuf>());
    let replace = (plan.overwrite.as_deref()).is_some_and(|allowed| allowed.contains(&path));
    let into = into.as_ref().unwrap_or(from);
    move_one(
        from,
        &renaming.now,
        (into, &last[0]),
        replace,
        progress,
        outcome,
    )?;
    if renaming.kind != EntryKind::Link {
        let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
        outcome
            .moved
            .push((plan.directory.join(&renaming.listed), real));
    }
    Ok(())
}

#[cfg(test)]
mod tests;
