//! The keys on a literate Haskell file's lines (ADR 0375, step 7): a line's indentation starts behind its `>`, for
//! every command here, and `RET` on such a line starts another with the `>`.
//!
//! Must not depend on: `command` or `keymap`; the commands call this.
//!
//! A `>` at a line's start is a mark for them all, also in a `\begin{code}` block, where no line of code starts so.

use std::borrow::Cow;

use super::newline::{Break, Planned, planned as plan};
use super::{Budget, python, text_of};
use crate::buffer::{Buffer, Mode};
use crate::editor::Editor;
use crate::indent::{self, Line};
use crate::rope::Rope;

/// The most bytes a line's mark takes: the `>` and the blank behind it.
pub(super) const MARK: usize = 2;

/// Whether `buffer` is a literate file of the person's.
pub(super) fn is_literate(buffer: &Buffer) -> bool {
    buffer.mode() == Mode::LiterateHaskell && !buffer.is_internal()
}

/// Where the indentation of line `row` starts in a buffer in `mode`: at the line's start, or in a literate file
/// behind its `>` and one blank.
pub(super) fn margin(mode: Mode, rope: &Rope, row: usize) -> usize {
    let start = rope.line_start(row);
    if mode != Mode::LiterateHaskell || rope.byte_at(start) != Some(b'>') {
        return start;
    }
    start + 1 + usize::from(matches!(rope.byte_at(start + 1), Some(b' ' | b'\t')))
}

impl Editor {
    /// Whether every cursor of the selected window is in the prose of a literate file, where `TAB` goes to the tab
    /// stops.
    pub(super) fn in_literate_prose(&self) -> bool {
        let (window, buffer) = self.current();
        if !is_literate(buffer) {
            return false;
        }
        let rope = buffer.text();
        let mut rows: Vec<usize> = (window.selections.iter())
            .map(|selection| rope.offset_to_point(selection.cursor).row)
            .collect();
        rows.dedup();
        !indent::literate_is_code(rope, &rows, &mut Budget::new()).contains(&true)
    }
}

/// What `RET` inserts at each of `cursors` in a literate file, given where each breaks its line: `breaks` is one or
/// more of `ending`.
pub(super) fn planned<'a>(
    buffer: &Buffer,
    (breaks, ending): (&str, &str),
    cursors: &[usize],
    spots: &[Break],
    budget: &mut Budget,
) -> Vec<Planned<'a>> {
    let rope = buffer.text();
    let settings = buffer.indent_settings();
    let rows: Vec<usize> = (cursors.iter())
        .map(|&at| rope.offset_to_point(at).row)
        .collect();
    let code = indent::literate_is_code(rope, &rows, budget);
    let mut lines = Vec::with_capacity(cursors.len() * 2);
    for ((&at, spot), &code) in cursors.iter().zip(spots).zip(&code) {
        if spot.between && code {
            lines.push(Line::Empty(at));
        }
        lines.push(Line::New(at));
    }
    let mut answers = indent::literate(rope, settings, &lines, budget).into_iter();
    let mut all = Vec::with_capacity(cursors.len());
    for (((&at, spot), &row), &code) in cursors.iter().zip(spots).zip(&rows).zip(&code) {
        let middle = (spot.between && code).then(|| answers.next()).flatten();
        let last = answers.next().unwrap_or(indent::Answer::Keep);
        let (start, margin) = (rope.line_start(row), margin(buffer.mode(), rope, row));
        if margin > start && at == start {
            // The line goes down with its mark.
            all.push(Planned {
                text: Cow::Owned(breaks.to_owned()),
                range: at..at,
                back: 0,
            });
            continue;
        }
        let last = python::pushed_down(rope, settings, buffer.mode(), spot, last);
        let mut mark = text_of(rope, start..margin);
        if mark == ">" && margin == rope.line_end(row) {
            mark.push(' ');
        }
        let (breaks, ending) = if mark.is_empty() || breaks.is_empty() {
            (breaks.to_owned(), ending.to_owned())
        } else {
            // Of several new lines, those before the last are empty lines of code.
            let more = breaks.len() / ending.len().max(1) - 1;
            let empty = format!("{ending}>").repeat(more);
            (format!("{empty}{ending}{mark}"), format!("{ending}{mark}"))
        };
        let made = plan(&breaks, &ending, settings, (at, spot), middle, last);
        all.push(Planned {
            text: Cow::Owned(made.text.into_owned()),
            range: made.range,
            back: made.back,
        });
    }
    all
}

#[cfg(test)]
mod tests;
