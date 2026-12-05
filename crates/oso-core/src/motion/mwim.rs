//! `C-a` and `C-e` as mwim moves them (ADR 0030): to a line's first non-blank character or
//! its start, and to the end of its code or its end. The code ends before trailing blanks, and
//! before a comment that ends the line after code, with the blanks between them (ADR 0111). The
//! comment is what highlighting says, so a comment marker inside a string is no comment, and
//! with no highlights the code ends where the text does.
//!
//! Must not depend on: `buffer`, `window` or `editor`; it reads a display snapshot and the
//! highlights it is given.
//!
//! - One seek in the highlights, at the line's last byte before its blanks: neighbouring runs
//!   never have the same highlight, and no query captures anything inside a comment, so that
//!   run is the whole comment.
//! - A line of nothing but a comment, or the inside of a block comment that began on an
//!   earlier line, has no code to stop at, and ends where its text does.
//! - The code ends where a display cluster starts, though a comment may start inside one.
//! - The walks back over blanks, behind the comment and before it, are one stop's reads, and
//!   none is read once the stop or the command has nothing left (ADR 0058).
//! - Just after a comment marker is typed, the highlights are a guess until the next report,
//!   which may not have seen the comment yet.

use super::{
    SEEK_COST, StopWalk, WalkBudget, buffer_line_at, buffer_line_end, cluster_start,
    clusters_before, hidden, line_start, target_row, to_line_end,
};
use crate::display_map::{CellKind, DisplayCluster, DisplayPoint, DisplaySnapshot};
use crate::selection::Selection;
use crate::syntax::{Highlight, Highlights};

/// Which lines `C-a` and `C-e` read, as mwim reads them through its mode's line functions
/// (ADR 0229, 5). They differ only at a fold. Org's are [`MwimLines::Display`], every other
/// mode's [`MwimLines::Buffer`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MwimLines {
    /// The buffer line the cursor is on, as Emacs's `beginning-of-line` and `end-of-line`
    /// read it, hidden text and all; where that is inside a fold, Emacs's point adjustment
    /// takes the cursor to the fold's edge.
    Buffer,
    /// The display line, which ends where its first buffer line does, as Org's
    /// `org-beginning-of-line` and `org-end-of-line` read a folded heading: from its start to
    /// the heading's end, before the fold.
    Display,
}

/// Moves `selection` as `C-a` does (mwim, ADR 0030): to the first non-blank
/// character of its line, or from there to the line's start, the line as `lines` reads it.
/// With `n` other than 1 it moves `n - 1` lines down first, and goes to the first non-blank
/// character.
pub fn toggle_line_start(
    display: &DisplaySnapshot,
    selection: &mut Selection,
    n: isize,
    lines: MwimLines,
    budget: &mut WalkBudget,
) {
    let cursor = selection.cursor;
    let (start, code) = match lines {
        MwimLines::Display => {
            let start = line_start(display, target_row(display, cursor, n));
            (start, first_non_blank(display, start, budget))
        }
        // As mwim does: the code's start from the buffer line's, hidden text and all; then
        // point adjustment takes it out of a fold.
        MwimLines::Buffer => {
            let start = buffer_line_at(display, cursor, n, 0);
            (start, first_non_blank_text(display, start, budget))
        }
    };
    let to = if n == 1 && cursor == code {
        start
    } else {
        code
    };
    selection.move_to(hidden::out_of_folds(display, cursor, to));
}

/// Moves `selection` as `C-e` does (mwim, ADR 0030): to the end of its line's code, before
/// trailing blanks and before a comment that `highlights` say ends the line (ADR 0111), or
/// from there to the line's end, the line as `lines` reads it. With `n` other than 1 it moves
/// `n - 1` lines down first, and goes to the end of the code.
pub fn toggle_line_end(
    display: &DisplaySnapshot,
    selection: &mut Selection,
    n: isize,
    lines: MwimLines,
    highlights: Option<&Highlights>,
    budget: &mut WalkBudget,
) {
    let cursor = selection.cursor;
    let end = match lines {
        MwimLines::Display => {
            let row = target_row(display, cursor, n);
            buffer_line_end(display, line_start(display, row))
        }
        MwimLines::Buffer => buffer_line_at(display, cursor, n, usize::MAX),
    };
    // A line that ends inside a fold ends there for its code too: what is hidden before it
    // is not read for blanks.
    let hidden = display
        .hidden_run(end, false)
        .is_some_and(|run| run.start < end);
    let code = if hidden {
        end
    } else {
        let row = display.offset_to_display_point(end).row;
        code_end(display, (row, end), highlights, &mut budget.stop())
    };
    if code == end || (n == 1 && cursor == code) {
        // As mwim does: point adjustment takes the line's end out of a fold.
        to_line_end(selection, hidden::out_of_folds(display, cursor, end));
    } else {
        selection.move_to(code);
    }
}

/// Where the code of `row`, which ends at `end`, ends: before its trailing blanks, and before a
/// comment that `highlights` say ends the row after code, and before the blanks before that
/// comment.
fn code_end(
    display: &DisplaySnapshot,
    (row, end): (usize, usize),
    highlights: Option<&Highlights>,
    walk: &mut StopWalk<'_>,
) -> usize {
    let text_end = end_before_blanks(display, end, walk);
    let Some(highlights) = highlights.filter(|_| walk.has_left()) else {
        return text_end;
    };
    let start = line_start(display, row);
    if text_end <= start {
        return text_end;
    }
    let Some((comment, Some(Highlight::Comment))) = highlights.run_at(text_end - 1) else {
        return text_end;
    };
    // A run may start inside a display cluster, as text after a prepended character joins it:
    // the code ends at a cluster's start, where a cursor can be.
    let comment = cluster_start(display, comment.start);
    if comment <= start {
        return text_end;
    }
    let code_end = end_before_blanks(display, comment, walk);
    if code_end == start {
        return text_end;
    }
    code_end
}

/// Whether `cluster` is blank: a tab, or text of nothing but white space, such as a
/// full-width space. Such text with a mark on it is not.
fn is_blank(cluster: &DisplayCluster<'_>) -> bool {
    match cluster.kind {
        CellKind::Tab => true,
        CellKind::Text => cluster.text.chars().all(char::is_whitespace),
        _ => false,
    }
}

/// Where the first non-blank cluster from `start` on its row starts, or the row's end if it
/// has none. A placeholder is not blank. A run of blanks past what a stop reads ends the search
/// where it got to.
fn first_non_blank(display: &DisplaySnapshot, start: usize, budget: &mut WalkBudget) -> usize {
    let mut walk = budget.stop();
    let mut end = start;
    if !walk.spend(SEEK_COST) {
        return end;
    }
    for cluster in display.clusters(display.offset_to_display_point(start)) {
        if !is_blank(&cluster) || !walk.spend(cluster.text.len()) {
            return cluster.offset;
        }
        end = cluster.offset + cluster.text.len();
    }
    end
}

/// Where the first non-blank character of the buffer line from `start` starts, hidden text
/// and all, as Emacs's `skip-syntax-forward` reads it, or the line's end if it has none. A run
/// of blanks past what a stop reads ends the search where it got to.
fn first_non_blank_text(display: &DisplaySnapshot, start: usize, budget: &mut WalkBudget) -> usize {
    let mut walk = budget.stop();
    let mut end = start;
    if !walk.spend(SEEK_COST) {
        return end;
    }
    for piece in display.pieces_after(start) {
        let blank = match piece.kind {
            CellKind::Tab => true,
            CellKind::Text => piece.text.chars().all(char::is_whitespace),
            _ => false,
        };
        if !blank || !walk.spend(piece.text.len()) {
            return piece.offset;
        }
        end = piece.offset + piece.text.len();
    }
    end
}

/// Where the text of the row up to `end` ends before the blanks it ends with, or the row's
/// start if it has nothing else. A run of blanks past what `walk` may read ends the search
/// where it got to.
fn end_before_blanks(display: &DisplaySnapshot, end: usize, walk: &mut StopWalk<'_>) -> usize {
    let mut point = display.offset_to_display_point(end);
    let row = point.row;
    let mut earliest = end;
    while point.column > 0 && walk.has_left() {
        let mut text_end = None;
        let mut first = None;
        let mut read = 0;
        for cluster in clusters_before(display, point, earliest) {
            first.get_or_insert((cluster.offset, cluster.column));
            read += cluster.text.len();
            if !is_blank(&cluster) {
                // A placeholder's text ends where its fold does (ADR 0229, 5).
                text_end = Some(hidden::cluster_text_end(display, &cluster));
            }
        }
        let spent = walk.spend(read + SEEK_COST);
        if let Some(text_end) = text_end {
            return text_end;
        }
        let Some((offset, column)) = first else {
            break;
        };
        earliest = offset;
        if !spent {
            return earliest;
        }
        point = DisplayPoint::new(row, column);
    }
    earliest
}

#[cfg(test)]
mod tests;
