//! Writing a file that a program waits for in place (ADR 0394): only one in a temporary directory,
//! where a program such as `crontab` refuses its copy if another file was put in its place.
//!
//! Must not depend on: `app`, or who waits.
//!
//! - **This is the one save that is not safe** (ADR 0059): a crash in the middle leaves the file half
//!   written. It is a copy that the program made, and the buffer keeps the whole text.
//! - Any other file, and one that is not this user's, has a second name or is gone, is saved as all
//!   are.
//! - Others can make files in such a directory. So the file is known by its device and inode as it is
//!   open, and not by its name, which may lead elsewhere a moment after a look.

use std::fs::{self, File};
use std::io::{self, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use oso_core::buffer::Baseline;
use oso_core::editor::SaveJob;
use oso_platform::{file_meta, privacy};

use super::{
    SaveError, Unsynced, Written, check_whole, unchanged_file, unless_unsupported, write_text,
};
use crate::loader::stamp_of;

/// Writes `job` in place, if it is to be: `None` if it is saved as all are.
pub(super) fn write(job: &SaveJob) -> Option<Result<Written, SaveError>> {
    write_among(job, &temporary_directories(), |file| write_text(file, job))
}

/// The system's temporary directories, by their real places.
fn temporary_directories() -> Vec<PathBuf> {
    ([std::env::temp_dir(), "/tmp".into(), "/var/tmp".into()].iter())
        .filter_map(|directory| fs::canonicalize(directory).ok())
        // A `TMPDIR` of `/` would take every file in.
        .filter(|directory| directory.parent().is_some())
        .collect()
}

/// [`write`], for the files below `directories`, `put` writing the text.
fn write_among(
    job: &SaveJob,
    directories: &[PathBuf],
    put: impl FnOnce(&File) -> io::Result<()>,
) -> Option<Result<Written, SaveError>> {
    let baseline = job.baseline.as_ref()?;
    let place: &Path = &baseline.location;
    if !job.waited_for
        || !directories
            .iter()
            .any(|directory| place.starts_with(directory))
    {
        return None;
    }
    let found = match unchanged_file(&job.path, baseline) {
        Ok(found) => found?,
        Err(error) => return Some(Err(error)),
    };
    if !privacy::is_this_users(&found) || !privacy::has_one_name(&found) {
        return None;
    }
    Some(over(job, baseline, put))
}

fn over(
    job: &SaveJob,
    baseline: &Baseline,
    put: impl FnOnce(&File) -> io::Result<()>,
) -> Result<Written, SaveError> {
    // It follows no link, and waits for nobody.
    let mut file = file_meta::open_for_writing(&baseline.location)?;
    let opened = file.metadata()?;
    let known = match (baseline.file, opened.is_file()) {
        (Some(known), true) => known,
        _ => return Err(SaveError::Conflict(None)),
    };
    let now = stamp_of(&opened)?;
    // A system that says no identity cannot tell the file from another put there.
    if now.identity.is_none() || known.identity != now.identity || !known.same_file(now) {
        return Err(SaveError::Conflict(Some(now)));
    }
    if !privacy::is_this_users(&opened) || !privacy::has_one_name(&opened) {
        return Err(SaveError::Conflict(Some(now)));
    }
    let written = || {
        put(&file)?;
        let end = file.stream_position()?;
        file.set_len(end)?;
        file.seek(SeekFrom::Start(0))?;
        check_whole(file.metadata()?.len(), job)?;
        unless_unsupported(file.sync_all())
    };
    let unsynced = written().map_err(SaveError::HalfWritten)?;
    Ok(Written {
        content: job.content,
        stamp: stamp_of(&file.metadata()?)?,
        unsynced: unsynced.map(Unsynced::File),
        quarantine_lost: None,
        moved: None,
    })
}

#[cfg(all(test, unix))]
mod tests;
