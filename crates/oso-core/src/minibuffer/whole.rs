//! Where the text and the annotation of a selected candidate go that shows whole (ADR 0361): the text on as many
//! lines as it takes, and the annotation on lines of its own below it.
//!
//! Must not depend on: `editor`, `command` or `keymap`; it places text in cells.
//!
//! - It is for a command that the person agrees to by `RET`, as the first one for a project's tests: what it says
//!   and what is said of it must not hide each other.
//! - Where one row has room for both, the row is as any other's.
//! - A line breaks after a blank, and in a word only where no line has room for that. The lines joined are the text:
//!   nothing is put in or left out, and the indent of the later ones is no part of them.
//! - With too few rows the text is cut, with `…`, and the annotation stays.

use std::ops::Range;

use super::{CUT, annotation_column, candidate_row, cells_of, cut_to, rows_of};
use crate::complete::{Candidate, Candidates};

/// The cells before each line of the text but its first.
const INDENT: usize = 4;

/// The cells before the annotation on its line.
const NOTE_INDENT: usize = 2;

/// The fewest cells a row has for its later lines to be indented.
const INDENTED: usize = 24;

/// The fewest cells of a single row for both.
const NARROW: usize = 6;

/// Where the parts of a candidate go that shows whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeRow {
    /// The bytes of the text on each line, in their order.
    pub lines: Vec<Range<usize>>,
    /// The cells before each line but the first.
    pub indent: usize,
    /// The text goes on after the last line, which a `…` ends.
    pub cut: bool,
    pub note: Option<WholeNote>,
}

/// Where the annotation goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WholeNote {
    /// The line that its first is on, and the cells before each of them.
    pub line: usize,
    pub column: usize,
    /// The bytes of it on each line.
    pub lines: Vec<Range<usize>>,
    pub cut: bool,
}

/// `text` on at most `rows` lines: the first one of `first` cells, if all fits on it, else each of `columns`.
fn lines_in(
    text: &str,
    (first, columns): (usize, usize),
    rows: usize,
) -> (Vec<Range<usize>>, bool) {
    if cells_of(text) <= first {
        (std::iter::once(0..text.len()).collect(), false)
    } else {
        rows_of(text, columns, rows)
    }
}

/// Where `text` and `note` go in at most `rows` lines of `columns` cells. The annotation has its lines first, and the
/// text those left, one at the least.
pub fn whole_row(text: &str, note: &str, columns: usize, rows: usize) -> WholeRow {
    let said = !note.is_empty();
    if said && rows < 2 {
        return beside(text, note, columns);
    }
    let indent = if columns < INDENTED { 0 } else { INDENT };
    let column = NOTE_INDENT.min(indent);
    let room = columns - column;
    let note = said.then(|| lines_in(note, (room, room), rows - 1));
    let below = note.as_ref().map_or(0, |(lines, _)| lines.len());
    let (lines, cut) = lines_in(text, (columns, columns - indent), (rows - below).max(1));
    let note = note.map(|(said, cut)| WholeNote {
        line: lines.len(),
        column,
        lines: said,
        cut,
    });
    WholeRow {
        lines,
        indent,
        cut,
        note,
    }
}

/// Both on one line, the text cut so that `note` has half of it, or all it needs. In a few cells only the text shows.
fn beside(text: &str, note: &str, columns: usize) -> WholeRow {
    let narrow = columns < NARROW;
    let room = if narrow {
        0
    } else {
        cells_of(note).min(columns / 2) + NOTE_INDENT
    };
    let (start, cut) = cut_to(text, columns - room);
    let column = cells_of(start) + cells_of(cut) + NOTE_INDENT;
    let (shown, end) = cut_to(note, columns.saturating_sub(column));
    let note = (!narrow).then(|| WholeNote {
        line: 0,
        column,
        lines: std::iter::once(0..shown.len()).collect(),
        cut: end == CUT,
    });
    WholeRow {
        lines: std::iter::once(0..start.len()).collect(),
        indent: 0,
        cut: cut == CUT,
        note,
    }
}

/// Whether `candidate` is one that shows whole while it is selected, and a row of `columns` cells whose annotations
/// start at `column` would hide a part of it.
fn hides(candidate: &Candidate, columns: usize, column: usize) -> bool {
    if !candidate.is_whole_when_selected() {
        return false;
    }
    let (text, note) = (candidate.text(), candidate.annotation());
    let row = candidate_row(text, candidate.binding(), note, columns, column);
    let said = note.is_empty() || matches!(row.annotation, Some((_, _, false)));
    row.text_cut || !said
}

/// The lines below its first that `candidate` takes in `rows` rows, or `None` if it shows as the others do.
fn lines_of(
    candidate: &Candidate,
    (columns, column): (usize, usize),
    rows: usize,
) -> Option<usize> {
    if columns == 0 || rows == 0 || !hides(candidate, columns, column) {
        return None;
    }
    let row = whole_row(candidate.text(), candidate.annotation(), columns, rows);
    let last = (row.note).map_or(row.lines.len(), |note| note.line + note.lines.len());
    Some(last.saturating_sub(1))
}

/// The column of the annotations of the first `rows` candidates from the one at the top.
fn column_of(candidates: &Candidates, columns: usize, rows: usize) -> usize {
    let named = (candidates.shown(rows)).map(|(_, one)| (one.text(), one.binding()));
    annotation_column(named, columns)
}

/// The lines below its first that the selected one of `candidates` takes in `rows` rows of `columns` cells.
pub(crate) fn lines_below(candidates: &Candidates, columns: usize, rows: usize) -> Option<usize> {
    let selected = candidates.selected_candidate()?;
    let column = column_of(candidates, columns, rows);
    lines_of(selected, (columns, column), rows)
}

/// The most lines that any of the first `rows` of `candidates` takes below its first, so that the list keeps its height
/// while the selected one changes.
pub(crate) fn most_lines_below(candidates: &Candidates, columns: usize, rows: usize) -> usize {
    let column = column_of(candidates, columns, rows);
    (candidates.shown(rows))
        .filter_map(|(_, one)| lines_of(one, (columns, column), rows))
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
