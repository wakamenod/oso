//! What a space's deletion does on the disk (ADR 0275, section 7, step 8a): it looks at the
//! space's directory and instructions for the plan, then moves the directory aside, into
//! `.deleted` beside it, by one rename on one file system (the orchestrator's Q8-2 (a)), and
//! copies the instructions into it (the author's Q8-4 (b)).
//!
//! Must not depend on: threads, the UI or `app`; it touches the disk, so it runs on a thread
//! apart.
//!
//! - The directory is checked as a start checks it ([`dir::movable`]): the one oso made, by its
//!   identity, private and the person's own, under a root others cannot change. One missing is
//!   only forgotten; any other refusal keeps the space.
//! - `.deleted` is made `0700`, or refused if it is looser or not the person's. The rename
//!   never follows a link and never replaces what is there: a name taken gets `-2`, `-3`.
//! - The instructions are copied whole, `0600`, into a new `instructions.md`, never over a
//!   file; only then is oso's own file removed. If the copy fails, the file stays, and so do the
//!   instructions.
//! - Nothing under `.deleted` is ever removed.

use std::ffi::OsStr;
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use oso_core::project::DirIdentity;
use oso_platform::file_meta::{Directory, open_regular_here, utc_offset_at};
use oso_platform::privacy::{PrivateDir, has_one_name, is_this_users, others_can_write};

use super::super::dir::{self, Refusal};

/// The directory deleted spaces' directories are moved into, beside them.
pub const DELETED: &str = ".deleted";
/// The name of the instructions' copy in the moved directory.
const COPY: &str = "instructions.md";
/// The largest instructions file copied: a larger one stays where it is.
const MAX_COPY: u64 = 1024 * 1024;
/// The most names tried for a directory moved aside on one day.
const MAX_TRIES: usize = 99;

/// What a deletion looks at for one space.
#[derive(Clone, Debug)]
pub struct Look {
    /// Its directory, if it has one, and its identity when oso made it.
    pub directory: Option<PathBuf>,
    pub identity: Option<DirIdentity>,
    /// Its instructions' file in oso's state directory, made or not; none without one.
    pub instructions: Option<PathBuf>,
    /// The directory of what its orchestrator on opencode was told, made or not (ADR 0341, step 9.5).
    pub orders: Option<PathBuf>,
}

/// Where a space's directory goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// It never had one.
    None,
    /// It is gone already: the space is only forgotten.
    Missing,
    /// It is moved here.
    Aside(PathBuf),
    /// It may not be moved, and why: the space is kept.
    Kept(String),
}

/// What the plan says of one space's disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looked {
    pub place: Place,
    /// Whether `handoff.md` is a file in its directory.
    pub handoff: bool,
    /// How many lines its instructions hold, none for 0, or why they cannot be read.
    pub instructions: Result<usize, String>,
}

/// What a move did: where the directory went, none if it had none or was gone, and whether the
/// instructions were copied there, or why they stay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moved {
    pub to: Option<PathBuf>,
    pub instructions: Result<bool, String>,
}

/// Today's date as `YYYYMMDD`, in the local time zone where it is read.
pub fn today(now: SystemTime) -> String {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let offset = i64::from(utc_offset_at(now).unwrap_or(0));
    let seconds = i64::try_from(since.as_secs()).unwrap_or(0) + offset;
    let date = oso_core::date::Date::from_days(seconds.div_euclid(86_400));
    format!("{:04}{:02}{:02}", date.year(), date.month(), date.day())
}

/// What the plan says of `look`'s space, were its directory moved `today`.
pub fn look(look: &Look, today: &str) -> Looked {
    let instructions = read_whole(look.instructions.as_deref())
        .map(|bytes| bytes.map_or(0, |bytes| lines(&bytes)));
    let Some(path) = &look.directory else {
        return Looked {
            place: Place::None,
            handoff: false,
            instructions,
        };
    };
    let place = match dir::movable(path, look.identity) {
        Err(Refusal::Missing(_)) => Place::Missing,
        Err(refusal) => Place::Kept(refusal.to_string()),
        Ok(()) => match aside_name(path, today) {
            Some((parent, name)) => Place::Aside(free(&parent.join(DELETED), &name)),
            None => Place::Kept("its directory has no parent".to_owned()),
        },
    };
    let handoff = matches!(place, Place::Aside(_))
        && std::fs::symlink_metadata(path.join("handoff.md")).is_ok_and(|meta| meta.is_file());
    Looked {
        place,
        handoff,
        instructions,
    }
}

/// Moves `look`'s space's directory aside `today`, then copies its instructions there. What its
/// orchestrator was told goes: oso made it of its own text and the space's record.
///
/// # Errors
///
/// Why the directory may not be moved, for the plan: nothing was done.
pub fn move_aside(look: &Look, today: &str) -> Result<Moved, String> {
    let moved = moved_aside(look, today)?;
    if let Some(orders) = &look.orders {
        crate::sessions::driver::opencode::orders::forget(orders);
    }
    Ok(moved)
}

/// [`move_aside`], but for what the orchestrator was told.
fn moved_aside(look: &Look, today: &str) -> Result<Moved, String> {
    let Some(path) = &look.directory else {
        return Ok(Moved {
            to: None,
            instructions: Ok(false),
        });
    };
    match dir::movable(path, look.identity) {
        Err(Refusal::Missing(_)) => {
            return Ok(Moved {
                to: None,
                instructions: Ok(false),
            });
        }
        Err(refusal) => return Err(refusal.to_string()),
        Ok(()) => {}
    }
    let (parent, base) = aside_name(path, today).ok_or("its directory has no parent")?;
    let name = path.file_name().ok_or("its directory has no name")?;
    let shown = |e: io::Error| format!("{}: {e}", parent.join(DELETED).display());
    PrivateDir::open(parent.join(DELETED)).map_err(shown)?;
    let from = Directory::open(&parent).map_err(shown)?;
    let into = (from.open_directory(OsStr::new(DELETED)).map_err(shown)?)
        .ok_or_else(|| format!("{} is not a directory", parent.join(DELETED).display()))?;
    let mut moved = None;
    for n in 1..=MAX_TRIES {
        let target = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        match from.rename_to(name, &into, OsStr::new(&target), false) {
            Ok(()) => {
                moved = Some(target);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    let target = moved.ok_or_else(|| format!("{MAX_TRIES} names in .deleted are taken"))?;
    let to = parent.join(DELETED).join(&target);
    let instructions = match &look.instructions {
        Some(file) => copy_instructions(file, &into, &target),
        None => Ok(false),
    };
    Ok(Moved {
        to: Some(to),
        instructions,
    })
}

/// The directory `path` is in, and the name it takes in `.deleted` `today`.
fn aside_name(path: &Path, today: &str) -> Option<(PathBuf, String)> {
    let parent = path.parent()?.to_owned();
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some((parent, format!("{name}-{today}")))
}

/// `name` in `deleted`, or the first of `name-2`, `name-3` that nothing is at, as the move
/// would take it now.
fn free(deleted: &Path, name: &str) -> PathBuf {
    (1..=MAX_TRIES)
        .map(|n| match n {
            1 => deleted.join(name),
            n => deleted.join(format!("{name}-{n}")),
        })
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or_else(|| deleted.join(name))
}

/// Copies the instructions at `file` into a new `instructions.md` in `target` in `into`, then
/// removes `file`: whether there were any, or why they stay.
fn copy_instructions(file: &Path, into: &Directory, target: &str) -> Result<bool, String> {
    let Some(bytes) = read_whole(Some(file))? else {
        return Ok(false);
    };
    let shown = |e: io::Error| format!("{target}/{COPY}: {e}");
    let moved = (into.open_directory(OsStr::new(target)).map_err(shown)?)
        .ok_or_else(|| format!("{target} is not a directory"))?;
    let mut copy = moved.create_file(OsStr::new(COPY), 0o600).map_err(shown)?;
    copy.write_all(&bytes).map_err(shown)?;
    copy.sync_all().map_err(shown)?;
    let (Some(parent), Some(name)) = (file.parent(), file.file_name()) else {
        return Err(format!("{} has no name", file.display()));
    };
    let gone = Directory::open(parent).and_then(|directory| directory.remove(name));
    gone.map_err(|e| format!("copied, but {} stays: {e}", file.display()))?;
    Ok(true)
}

/// The whole file of instructions at `file`, read as `read_instructions` reads it but not cut:
/// none when it, or its directory, is missing, or none is given.
fn read_whole(file: Option<&Path>) -> Result<Option<Vec<u8>>, String> {
    let Some(file) = file else {
        return Ok(None);
    };
    if let Some(directory) = file.parent() {
        match PrivateDir::existing(directory) {
            Ok(Some(_)) => {}
            Ok(None) => return Ok(None),
            Err(e) => return Err(format!("{}: {e}", directory.display())),
        }
    }
    let (mut handle, meta) = match open_regular_here(file) {
        Ok(Some(opened)) => opened,
        Ok(None) => return Err(format!("{} is not a plain file", file.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", file.display())),
    };
    if !has_one_name(&meta) || !is_this_users(&meta) || others_can_write(&meta) {
        return Err(format!(
            "{} is not a plain file yours alone",
            file.display()
        ));
    }
    if meta.len() > MAX_COPY {
        return Err(format!(
            "{} is larger than {MAX_COPY} bytes",
            file.display()
        ));
    }
    let mut bytes = Vec::new();
    (handle.read_to_end(&mut bytes)).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(Some(bytes).filter(|bytes| !bytes.is_empty()))
}

/// How many lines `bytes` hold, the last one counted without its newline.
fn lines(bytes: &[u8]) -> usize {
    let breaks = bytes.iter().filter(|&&b| b == b'\n').count();
    breaks + usize::from(bytes.last().is_some_and(|&b| b != b'\n'))
}

#[cfg(all(test, unix))]
mod tests;
