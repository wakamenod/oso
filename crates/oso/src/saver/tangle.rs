//! Writing a tangled target (ADR 0228, "Tangle: writing the targets"), on the tangle's own
//! thread, never the UI thread: through the steps a save takes (the order at the top of
//! `saver`), with the target's bytes in place of a buffer's text.
//!
//! Must not depend on: `app`, winit or the GPU; the caller says what to write.
//!
//! - [`look`] is asked of every target before anything is written, and finds what makes one a
//!   target that is refused: a directory, something other than a regular file, a file this user
//!   may not write, or the Org file itself by any name, a link or a second name included.
//! - [`write`] writes one target. Bytes the file already holds are not written, so its time
//!   and mode stay. A link is followed and its target written. An existing file keeps its owner,
//!   access list and mode, unless a mode is given; a new one takes what a file made there gets,
//!   then the mode given, and `mkdirp` makes its missing directories. A second name breaks, as
//!   a save's does (ADR 0059).
//! - Errors name nothing of the bytes.

use std::fs::{self, File, Metadata};
use std::io::{self, Read, Write};
use std::path::Path;

use oso_core::buffer::Baseline;
use oso_platform::file_meta;

use super::{SaveError, Source, WRITE_SIZE, prepare_with};
use crate::loader::{location, parent, stamp_of, surely_same_file};

/// Why a target is refused before anything is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unwritable {
    Directory,
    /// A pipe, a device or a socket.
    Special,
    /// This user may not write it. Emacs deletes it and makes a new one; oso does not override
    /// protection without a word.
    ReadOnly,
    /// The Org file itself, by a link or a second name.
    Source,
}

impl std::fmt::Display for Unwritable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Directory => "is a directory",
            Self::Special => "is not a regular file",
            Self::ReadOnly => "is read-only",
            Self::Source => "is the Org file itself",
        })
    }
}

/// How a target's write ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// Nothing was there: the file was made.
    Created,
    /// The file held other bytes: it was replaced.
    Written,
    /// The file held these bytes: nothing was written.
    Unchanged,
    /// Nothing was written, for this reason, which quotes none of the bytes.
    Failed(String),
}

/// What makes the target at `path` one that is refused, if anything, the Org file being at
/// `source`. Nothing there is no refusal.
///
/// # Errors
///
/// If what is there cannot be told.
pub(crate) fn look(path: &Path, source: &Path) -> io::Result<Option<Unwritable>> {
    let place = location(path)?;
    let found = match fs::symlink_metadata(&place) {
        Ok(found) => found,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    if found.is_dir() {
        return Ok(Some(Unwritable::Directory));
    }
    if !found.is_file() {
        return Ok(Some(Unwritable::Special));
    }
    let source_place = location(source)?;
    let same = match fs::metadata(&source_place) {
        Ok(org) => surely_same_file(&org, &found),
        Err(_) => false,
    };
    if same || source_place == place {
        return Ok(Some(Unwritable::Source));
    }
    // Opening for writing changes nothing, and does not wait on a pipe swapped in since.
    match file_meta::open_for_writing(&place) {
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => Ok(Some(Unwritable::ReadOnly)),
        Err(e) => Err(e),
    }
}

/// Writes `bytes` to the target at `path`, with `mode` if given, its missing directories made
/// if `mkdirp`.
pub(crate) fn write(path: &Path, bytes: &[u8], mode: Option<u32>, mkdirp: bool) -> Outcome {
    let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        write_target(path, bytes, mode, mkdirp)
    }))
    .unwrap_or(Err(SaveError::Panicked));
    match written {
        Ok(outcome) => outcome,
        Err(error) => Outcome::Failed(said(&error)),
    }
}

fn write_target(
    path: &Path,
    bytes: &[u8],
    mode: Option<u32>,
    mkdirp: bool,
) -> Result<Outcome, SaveError> {
    let mut place = location(path)?;
    let file = match fs::symlink_metadata(&place) {
        Ok(found) if found.is_file() => {
            if holds(&place, &found, bytes)? {
                return Ok(Outcome::Unchanged);
            }
            Some(stamp_of(&found)?)
        }
        Ok(_) => return Err(SaveError::Io(io::Error::other("not a regular file"))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let directory = parent(&place);
            if fs::symlink_metadata(directory).is_err() {
                if !mkdirp {
                    return Err(SaveError::Io(io::Error::other(
                        "its directory does not exist; :mkdirp yes makes it",
                    )));
                }
                fs::create_dir_all(directory)?;
                // Its directory is real now, and is read as such.
                place = location(path)?;
            }
            None
        }
        Err(e) => return Err(e.into()),
    };
    let target = Target {
        path,
        baseline: Baseline {
            location: place,
            file,
        },
        bytes,
        mode,
    };
    let (_, unsynced, _) = prepare_with(&target, File::sync_all)?.place(&target)?;
    if let Some(unsynced) = unsynced {
        log::warn!(
            "a tangled target is in place, but the disk did not confirm all of it: {unsynced:?}"
        );
    }
    Ok(if file.is_some() {
        Outcome::Written
    } else {
        Outcome::Created
    })
}

/// Whether the regular file at `place`, `found` by its look, holds exactly `bytes`. Read
/// without waiting on what may have been swapped in since, and only as far as they agree.
fn holds(place: &Path, found: &Metadata, bytes: &[u8]) -> io::Result<bool> {
    if found.len() != bytes.len() as u64 {
        return Ok(false);
    }
    let Some((mut file, opened)) = file_meta::open_regular_here(place)? else {
        return Ok(false);
    };
    if !surely_same_file(found, &opened) && cfg!(unix) {
        return Ok(false);
    }
    let mut buffer = vec![0; WRITE_SIZE.min(bytes.len().max(1))];
    let mut at = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(at == bytes.len());
        }
        let Some(want) = bytes.get(at..at + read) else {
            return Ok(false);
        };
        if *want != buffer[..read] {
            return Ok(false);
        }
        at += read;
    }
}

/// A target's bytes as a save writes them.
struct Target<'a> {
    path: &'a Path,
    baseline: Baseline,
    bytes: &'a [u8],
    mode: Option<u32>,
}

impl Source for Target<'_> {
    fn path(&self) -> &Path {
        self.path
    }
    fn baseline(&self) -> Result<&Baseline, SaveError> {
        Ok(&self.baseline)
    }
    fn write_to(&self, file: &File) -> io::Result<()> {
        let mut out = io::BufWriter::with_capacity(WRITE_SIZE, file);
        out.write_all(self.bytes)?;
        out.flush()
    }
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn mode(&self) -> Option<u32> {
        self.mode
    }
}

/// What a failed write says, quoting none of the bytes.
fn said(error: &SaveError) -> String {
    match error {
        SaveError::Conflict(_) => "it changed while it was written, and was kept".into(),
        SaveError::Elsewhere => "its path led elsewhere while it was written".into(),
        SaveError::AccessList(e) => format!("its access list: {e}"),
        SaveError::ListForbidsReplacing(_) => "its access list forbids replacing it".into(),
        SaveError::Io(e) | SaveError::HalfWritten(e) => e.to_string(),
        SaveError::Panicked => "the write panicked".into(),
        SaveError::UnknownLocation
        | SaveError::Gone
        | SaveError::Exists { .. }
        | SaveError::OpenElsewhere
        | SaveError::IntoConfiguration
        | SaveError::PersonsFile => "it could not be written".into(),
    }
}

#[cfg(all(test, unix))]
mod tests;
