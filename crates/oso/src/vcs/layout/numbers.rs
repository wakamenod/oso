//! The one column a status's counts stand in, past its longest path that leaves them room (ADR
//! 0355), for the narrowest window that shows it.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; these are pure functions of the
//! files listed and the view.
//!
//! - Every counted file of the status has its part in it, folded or not, so that folding a section
//!   moves no number.
//! - A file whose path is too long for the counts to fit past it stands apart: its counts follow
//!   its path, and the others keep the column. A path is never cut, and no line wraps for the
//!   column's sake.
//! - The column shown before stays while it is wide enough and fits, so that numbers do not jump
//!   from side to side as files are staged. It goes with the last counted file.

use oso_core::display_map::text_clusters;

use super::file_line::shown_path;
use super::write::ICON_CELLS;
use super::{File, MAX_FILES, Section, View};

/// A file's letters, and the blank past them.
const LETTERS: usize = 3;
/// The blanks between the longest path and the counts.
const GAP: usize = 2;
/// The cells `binary` takes in place of counts.
const BINARY: usize = "binary".len();

/// The column in which the files' counts stand, past the paths, and how wide each side is, its
/// sign included: `+3` and `-1` end where the widest of theirs does (ADR 0355).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Numbers {
    pub(crate) column: usize,
    pub(crate) added: usize,
    pub(crate) removed: usize,
    /// How wide the word in place of a binary file's counts is, where one stands in the column.
    pub(crate) binary: usize,
    /// The least columns a line needs for the next file to have its counts in the column, where
    /// some are too long for it and theirs follow their paths.
    pub(crate) next: Option<usize>,
}

impl Numbers {
    /// The column past the counts.
    pub(crate) fn end(self) -> usize {
        self.column + self.added + 1 + self.removed
    }

    /// The least columns a line needs to show all that stands in the column.
    pub(crate) fn least(self) -> usize {
        self.end().max(self.column + self.binary)
    }
}

/// The column past `path`, a file's as its line shows it.
pub(super) fn path_end(path: &[u8], view: &View) -> usize {
    let start = LETTERS + view.icons.map_or(0, |_| ICON_CELLS);
    let path = String::from_utf8_lossy(path);
    let cells = text_clusters(&path, start).map(|cluster| cluster.cells);
    start + cells.sum::<usize>()
}

/// The files of `sections` with lines counted, or binary.
fn counted(sections: &[(Section, Vec<File>)]) -> impl Iterator<Item = &File> {
    (sections.iter())
        .flat_map(|(_, files)| files.iter().take(MAX_FILES))
        .filter(|file| file.counts.is_some())
}

/// The column `file`'s counts need alone, each side as wide as its own. None for a file with none.
fn alone(file: &File, view: &View) -> Option<Numbers> {
    let counts = file.counts?;
    let (added, removed) = counts.map_or((0, 0), |(a, r)| (1 + digits(a), 1 + digits(r)));
    Some(Numbers {
        column: path_end(&shown_path(file), view) + GAP,
        added,
        removed,
        binary: if counts.is_none() { BINARY } else { 0 },
        next: None,
    })
}

/// The column that holds what both `a` and `b` do.
fn both(a: Numbers, b: Numbers) -> Numbers {
    Numbers {
        column: a.column.max(b.column),
        added: a.added.max(b.added),
        removed: a.removed.max(b.removed),
        binary: a.binary.max(b.binary),
        next: a.next,
    }
}

/// `numbers`, if `file`'s counts stand in them, and not right after its path.
pub(super) fn holding(numbers: Option<Numbers>, file: &File, view: &View) -> Option<Numbers> {
    let alone = alone(file, view)?;
    numbers.filter(|numbers| both(*numbers, alone) == *numbers)
}

/// Where the counts of `sections`' files stand in the columns `view` says: past the longest path
/// that leaves them room. None where no file's fit.
pub(super) fn of(sections: &[(Section, Vec<File>)], view: &View) -> Option<Numbers> {
    let fits = |numbers: &Numbers| {
        view.columns
            .is_none_or(|columns| numbers.least() <= columns)
    };
    let mut files: Vec<Numbers> = (counted(sections))
        .filter_map(|file| alone(file, view))
        .collect();
    files.sort_unstable_by_key(|alone| (alone.column, alone.least()));
    let (mut need, mut apart) = (None, Vec::new());
    for alone in files {
        let more = need.map_or(alone, |need| both(need, alone));
        if fits(&more) {
            need = Some(more);
        } else {
            apart.push(alone);
        }
    }
    let mut need = need?;
    need.next = (apart.into_iter())
        .map(|alone| both(need, alone).least())
        .min();
    let kept = view.numbers.map(|shown| both(need, shown));
    Some(kept.filter(fits).unwrap_or(need))
}

/// The most lines one of `sections`' files changes.
pub(super) fn largest(sections: &[(Section, Vec<File>)]) -> u64 {
    counted(sections)
        .filter_map(|file| file.counts.flatten())
        .map(|(added, removed)| added.saturating_add(removed))
        .max()
        .unwrap_or(0)
}

fn digits(number: u64) -> usize {
    number.checked_ilog10().map_or(1, |log| log as usize + 1)
}

#[cfg(test)]
mod tests;
