//! The files with breakpoints that are not open (ADR 0371), read just before a build, off the UI thread, so
//! that each line is known in the text that the program is built from.
//!
//! Must not depend on: the editor's state or a process.
//!
//! - Only regular files of the project, links followed, and none whose name may hold secrets: at most
//!   [`MAX_FILE`] each and [`MAX_ALL`] in all.
//! - The text is let go once the lines are found.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use oso_core::buffer::{Buffer, DiskState, Unplaced};
use oso_core::display_map::TabWidth;
use oso_core::editor::{BuiltFile, ClosedFile};
use oso_core::load::decode_all;
use oso_platform::file_meta;

use crate::loader::watch::state_of;

/// The largest file read, as of the open files' texts kept.
const MAX_FILE: u64 = 8 << 20;
/// The most bytes read for one start.
const MAX_ALL: u64 = 64 << 20;

/// Reads each of `closed` for the project at `root`.
pub(super) fn read(root: &Path, closed: Vec<ClosedFile>) -> Vec<BuiltFile> {
    let mut left = MAX_ALL;
    (closed.into_iter())
        .map(|file| read_one(root, file, &mut left))
        .collect()
}

fn read_one(root: &Path, closed: ClosedFile, left: &mut u64) -> BuiltFile {
    let place = fs::canonicalize(&closed.path).ok();
    let Some(place) =
        place.filter(|place| fs::canonicalize(root).is_ok_and(|root| place.starts_with(root)))
    else {
        return closed.not_read(Unplaced::NotRead);
    };
    if Buffer::name_may_hold_secrets(&place) {
        return closed.not_read(Unplaced::Secret);
    }
    let Ok(Some((file, meta))) = file_meta::open_regular_here(&place) else {
        return closed.not_read(Unplaced::NotRead);
    };
    if meta.len() > MAX_FILE {
        return closed.not_read(Unplaced::TooLarge);
    }
    if meta.len() > *left {
        return closed.not_read(Unplaced::NoRoom);
    }
    let len = meta.len();
    *left -= len;
    let DiskState::File(stamp) = state_of(Ok(meta)) else {
        return closed.not_read(Unplaced::NotRead);
    };
    let mut bytes = Vec::new();
    match file.take(len + 1).read_to_end(&mut bytes) {
        Ok(read) if read as u64 == len => {}
        // Written meanwhile.
        _ => return closed.not_read(Unplaced::OnDisk),
    }
    let text = decode_all(&bytes, TabWidth::default()).text().clone();
    closed.read(place, stamp, &text)
}

#[cfg(all(test, unix))]
mod tests;
