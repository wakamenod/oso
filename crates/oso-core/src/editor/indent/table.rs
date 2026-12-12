//! `C-c C-c` in Markdown (`markdown-table-align`, ADR 0286, PR 2): the table at each cursor
//! aligned, its pipes lined up, each cursor kept in its cell's text. The aligner is
//! [`align`]'s, text to text, written so that Org's tables can use it too.
//!
//! Must not depend on: `command` or `keymap`; the command calls this.
//!
//! - A table is the run of rows around a cursor's line: lines whose first byte past their blanks
//!   is `|`. One inside fenced code is none, fences read from the buffer's start as heading
//!   motion reads them, within a walk budget.
//! - Each table is aligned once, however many cursors it holds; all of them are one edit, one
//!   undo step. A table already aligned is left alone.
//! - The rows go back with the first row's line break. At most [`MAX_TABLE`] bytes of rows are read.

use std::fmt;
use std::ops::Range;

use super::Editor;
use crate::buffer::{EditError, Mode, Replacement};
use crate::motion::{WalkBudget, markdown_fenced_at};
use crate::rope::Rope;
use crate::selection::{Selection, SelectionSet};

pub(crate) mod align;

use align::Style;

/// The most bytes of rows one table may hold to be aligned on the UI thread.
const MAX_TABLE: usize = 1 << 20;

/// The bytes of a line read to tell whether it is a row: its blanks and its first pipe.
const HEAD: usize = 256;

/// Why no table was aligned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableError {
    /// No cursor is in a table of a Markdown buffer.
    NotInTable,
    /// A table holds more than [`MAX_TABLE`] bytes.
    TooLarge,
    /// The text before a table is too long to tell whether the table is in fenced code.
    TooFar,
    /// The edit failed.
    Edit(EditError),
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotInTable => f.write_str("Not in a table"),
            Self::TooLarge => f.write_str("Table too large to align"),
            Self::TooFar => f.write_str("Too much text before the table to read"),
            Self::Edit(error) => error.fmt(f),
        }
    }
}

impl From<EditError> for TableError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

/// A table to align: its rows, where they start and end, and its lines aligned.
struct Planned {
    rows: Range<usize>,
    /// The first row's line break, which every row gets.
    ending: &'static str,
    range: Range<usize>,
    before: Vec<String>,
    after: align::Aligned,
}

impl Editor {
    /// Aligns the Markdown table at each cursor (`markdown-table-align`, `C-c C-c`): each
    /// column's cells padded to the widest, in display cells, between pipes that line up, the
    /// separator row's colons kept. Each cursor stays in its cell's text. One edit.
    ///
    /// # Errors
    ///
    /// Nothing changes: a buffer not in Markdown or read-only, no cursor in a table outside
    /// fenced code, a table over [`MAX_TABLE`] bytes, or too much text before one to read.
    pub fn markdown_align_table(&mut self) -> Result<(), TableError> {
        let (window, buffer) = self.current();
        if buffer.mode() != Mode::Markdown || buffer.is_internal() {
            return Err(TableError::NotInTable);
        }
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason).into());
        }
        let rope = buffer.text();
        let display = buffer.display();
        let cursors: Vec<usize> = window.selections.iter().map(|s| s.cursor).collect();
        let primary = window.selections.primary_index();
        let mut tables: Vec<Range<usize>> = Vec::new();
        for &at in &cursors {
            let row = rope.offset_to_point(at).row;
            if tables.iter().any(|rows| rows.contains(&row)) {
                continue;
            }
            if let Some(rows) = table_rows(rope, row)? {
                tables.push(rows);
            }
        }
        // The tables are in the cursors' order, ascending: one pass reads where each starts.
        tables.sort_by_key(|rows| rows.start);
        let starts: Vec<usize> = tables
            .iter()
            .map(|rows| rope.line_start(rows.start))
            .collect();
        let fenced = markdown_fenced_at(&display, &starts, &mut WalkBudget::new())
            .ok_or(TableError::TooFar)?;
        let mut planned = Vec::with_capacity(tables.len());
        for ((rows, start), fenced) in tables.into_iter().zip(starts).zip(fenced) {
            if fenced {
                continue;
            }
            let range = start..rope.line_end(rows.end - 1);
            let before: Vec<String> = rows
                .clone()
                .map(|row| {
                    rope.chunks_in_range(rope.line_start(row)..rope.line_end(row))
                        .collect()
                })
                .collect();
            let lines: Vec<&str> = before.iter().map(String::as_str).collect();
            let after = align::align(&lines, Style::Gfm);
            planned.push(Planned {
                ending: ending(rope, rows.start),
                rows,
                range,
                before,
                after,
            });
        }
        if planned.is_empty() {
            return Err(TableError::NotInTable);
        }
        let texts: Vec<String> = planned
            .iter()
            .map(|table| table.after.lines.join(table.ending))
            .collect();
        let targets = targets(rope, &cursors, &planned, &texts);
        let edits: Vec<Replacement<'_>> = planned
            .iter()
            .zip(&texts)
            .filter(|(table, text)| !same(rope, &table.range, text))
            .map(|(table, text)| Replacement {
                range: table.range.clone(),
                text,
            })
            .collect();
        if edits.is_empty() {
            return Ok(());
        }
        let id = window.buffer();
        self.apply_edits(id, &edits)?;
        let window = &mut self.windows[self.selected];
        let selections = targets.into_iter().map(Selection::at).collect();
        if let Some(set) = SelectionSet::from_parts(selections, primary) {
            window.selections = set.with_ring(*window.selections.mark_ring());
        }
        Ok(())
    }
}

/// Whether `range` of `rope` holds `text`.
fn same(rope: &Rope, range: &Range<usize>, text: &str) -> bool {
    range.len() == text.len()
        && rope
            .chunks_in_range(range.clone())
            .scan(0, |at, chunk| {
                let start = *at;
                *at += chunk.len();
                Some(text.as_bytes().get(start..*at) == Some(chunk.as_bytes()))
            })
            .all(|same| same)
}

/// The line break after line `row`: `\r\n` or `\n`.
fn ending(rope: &Rope, row: usize) -> &'static str {
    let end = rope.line_end(row);
    match rope.byte_at(end) {
        Some(b'\r') => "\r\n",
        _ => "\n",
    }
}

/// Whether the line `row` is a table's row, from its first [`HEAD`] bytes.
fn is_row(rope: &Rope, row: usize) -> bool {
    let start = rope.line_start(row);
    let end = rope.line_end(row).min(start + HEAD);
    let head: String = rope.chunks_in_range(start..end).collect();
    align::is_row(&head, Style::Gfm)
}

/// The rows of the table on line `row`, if it is a row.
///
/// # Errors
///
/// [`TableError::TooLarge`] past [`MAX_TABLE`] bytes of rows.
fn table_rows(rope: &Rope, row: usize) -> Result<Option<Range<usize>>, TableError> {
    if !is_row(rope, row) {
        return Ok(None);
    }
    let mut bytes = rope.line_len(row);
    let mut first = row;
    while first > 0 && is_row(rope, first - 1) {
        first -= 1;
        bytes += rope.line_len(first);
        if bytes > MAX_TABLE {
            return Err(TableError::TooLarge);
        }
    }
    let mut end = row + 1;
    while end < rope.line_count() && is_row(rope, end) {
        bytes += rope.line_len(end);
        end += 1;
        if bytes > MAX_TABLE {
            return Err(TableError::TooLarge);
        }
    }
    if bytes > MAX_TABLE {
        return Err(TableError::TooLarge);
    }
    Ok(Some(first..end))
}

/// Where each of `cursors` goes once the tables of `planned` are `texts`: in its cell's text
/// in a table, shifted by the tables before it elsewhere.
fn targets(rope: &Rope, cursors: &[usize], planned: &[Planned], texts: &[String]) -> Vec<usize> {
    cursors
        .iter()
        .map(|&at| {
            let (mut added, mut removed) = (0usize, 0usize);
            for (table, text) in planned.iter().zip(texts) {
                if at > table.range.end {
                    added += text.len();
                    removed += table.range.len();
                    continue;
                }
                if at < table.range.start {
                    break;
                }
                let row = rope.offset_to_point(at).row;
                let index = row - table.rows.start;
                let above: usize = table.after.lines[..index]
                    .iter()
                    .map(|line| line.len() + table.ending.len())
                    .sum();
                let line = &table.after.lines[index];
                let column = at - rope.line_start(row);
                let to = align::follow(
                    &table.before[index],
                    column,
                    &table.after.starts[index],
                    line.len(),
                );
                return table.range.start + added - removed + above + to;
            }
            at + added - removed
        })
        .collect()
}

#[cfg(test)]
mod tests;
