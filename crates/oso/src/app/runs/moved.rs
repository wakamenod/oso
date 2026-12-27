//! Where the line that a run named is now (ADR 0361, step 2b), off the UI thread: the text the
//! run read is compared with the open buffer's, line by line.
//!
//! Must not depend on: the editor or the UI thread.
//!
//! - A line goes where the comparison puts it, which takes no account of the blanks around a line,
//!   as code put in a block is indented. One in a part that was replaced goes as far into
//!   the new part, at most to its last line, so that a line being mended is still the place; one
//!   that was deleted goes to the line that stands there now.
//! - A place is taken as written, and said to have [`CHANGED`], when its file, in no buffer the
//!   run is known to have read, was modified after oso read the line that names it; when the
//!   buffer had unsaved edits as the run began; and when the comparison passed [`DEADLINE`].
//! - Not from the run's start: a run may format files or write code before it fails.
//! - Each file is looked at and compared once a look, and nothing of a text reaches a log.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use oso_core::editor::RunOpen;
use oso_core::rope::Rope;
use similar::{Algorithm, DiffOp, capture_diff_slices_deadline};

use crate::sessions::paths::resolved;

/// What is said of a place whose line may have moved, unknown to oso.
pub(super) const CHANGED: &str = "changed since the run";
/// How long the comparison of one file may take.
const DEADLINE: Duration = Duration::from_millis(200);
/// The most lines of a text that is compared, as a comparison keeps some bytes of each.
const MAX_LINES: usize = 200_000;

/// The line a place is on now, from 1, and whether it is only taken as written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct At {
    pub(super) line: usize,
    pub(super) changed: bool,
}

/// The line a run named, from 1, and when oso read it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Told {
    pub(super) line: usize,
    pub(super) at: Option<SystemTime>,
}

/// What a look knows of the files its places are in.
#[derive(Debug, Default)]
pub(super) struct Settler {
    open: Vec<RunOpen>,
    /// The places, by their numbers in the run.
    told: HashMap<usize, Told>,
    files: HashMap<PathBuf, File>,
}

/// A file as it was found.
#[derive(Debug)]
enum File {
    /// Open, and how its text differs from the one the run read.
    Open(Vec<DiffOp>),
    /// Open, with no way to tell.
    Unknown,
    /// Known by its stamp alone.
    Closed(Option<SystemTime>),
}

impl Settler {
    pub(super) fn new(open: Vec<RunOpen>, told: HashMap<usize, Told>) -> Self {
        Self {
            open,
            told,
            files: HashMap::new(),
        }
    }

    /// Where `place` is now in the file at `path`.
    pub(super) fn settle(&mut self, place: usize, path: &Path) -> At {
        let Some(told) = self.told.get(&place).copied() else {
            return At {
                line: 1,
                changed: false,
            };
        };
        let open = &self.open;
        let file = (self.files.entry(path.to_owned())).or_insert_with(|| look(open, path));
        let (line, changed) = match file {
            File::Open(ops) => (moved(ops, told.line), false),
            File::Unknown => (told.line, true),
            File::Closed(modified) => {
                let later = |(modified, told)| modified > told;
                (told.line, modified.zip(told.at).is_some_and(later))
            }
        };
        At { line, changed }
    }
}

fn look(open: &[RunOpen], path: &Path) -> File {
    let real = resolved(path);
    let found = real.as_ref().and_then(|real| {
        (open.iter()).find(|open| open.location == *real || open.location == path)
    });
    match found {
        Some(RunOpen {
            then: Some(then),
            now,
            ..
        }) => compared(then, now, DEADLINE).map_or(File::Unknown, File::Open),
        Some(_) => File::Unknown,
        None => {
            let metadata = real.and_then(|real| std::fs::metadata(real).ok());
            File::Closed(metadata.and_then(|of| of.modified().ok()))
        }
    }
}

/// How `now` differs from `then`, by lines; `None` if it cannot be told in time.
fn compared(then: &Rope, now: &Rope, deadline: Duration) -> Option<Vec<DiffOp>> {
    if then.line_count().max(now.line_count()) > MAX_LINES {
        return None;
    }
    let (then, now) = (then.to_string(), now.to_string());
    if then == now {
        return Some(Vec::new());
    }
    let (then, now): (Vec<&str>, Vec<&str>) = (
        then.lines().map(str::trim).collect(),
        now.lines().map(str::trim).collect(),
    );
    let started = Instant::now();
    let until = Some(started + deadline);
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &then, &now, until);
    (started.elapsed() < deadline).then_some(ops)
}

/// Where the line `line`, from 1, is after `ops`.
fn moved(ops: &[DiffOp], line: usize) -> usize {
    let row = line.saturating_sub(1);
    let Some(op) = ops.iter().find(|op| op.old_range().contains(&row)) else {
        return line;
    };
    let (old, new) = (op.old_range(), op.new_range());
    let into = match op {
        DiffOp::Equal { .. } => row - old.start,
        DiffOp::Replace { .. } => (row - old.start).min(new.len().saturating_sub(1)),
        DiffOp::Delete { .. } | DiffOp::Insert { .. } => 0,
    };
    new.start + into + 1
}

#[cfg(all(test, unix))]
#[path = "moved_tests.rs"]
mod tests;
