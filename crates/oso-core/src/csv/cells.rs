//! The fields of a text in columns one after another, each with where it is (ADR 0384), for moving from
//! one to the next, for the name of a column and for copying one.
//!
//! Must not depend on: anything of the editor's; it is fed a text's bytes.

use std::ops::Range;

use super::{Place, Separator};

/// A field: its column, counted from 0, and where it is in the text, its quotes included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    /// Where its row starts.
    pub(crate) row: usize,
    pub(crate) column: usize,
    pub(crate) range: Range<usize>,
}

/// The fields of a text's bytes, from a row's start on, in order. A blank line is no row.
pub(crate) struct Cells<I> {
    bytes: I,
    separator: u8,
    place: Place,
    /// Where the next byte is, and the one before it.
    at: usize,
    last: u8,
    /// Where the row and the field being read start, and the field's column.
    row: usize,
    start: usize,
    column: usize,
    done: bool,
}

impl<I: Iterator<Item = u8>> Cells<I> {
    /// The fields of `bytes`, which start at the offset `at`, at a row's start.
    pub(crate) fn new(bytes: I, at: usize, separator: Separator) -> Self {
        Self {
            bytes,
            separator: separator.byte(),
            place: Place::Start,
            at,
            last: b'\n',
            row: at,
            start: at,
            column: 0,
            done: false,
        }
    }

    /// The field that ends at the offset `end`, or none for a blank line.
    fn cell(&self, end: usize) -> Option<Cell> {
        let blank = self.column == 0 && end == self.start;
        (!blank).then_some(Cell {
            row: self.row,
            column: self.column,
            range: self.start..end,
        })
    }
}

impl<I: Iterator<Item = u8>> Iterator for Cells<I> {
    type Item = Cell;

    fn next(&mut self) -> Option<Cell> {
        while !self.done {
            let Some(byte) = self.bytes.next() else {
                self.done = true;
                return self.cell(self.at);
            };
            let quoted = self.place == Place::Quoted;
            self.place = self.place.past_byte(byte, Some(self.separator));
            let (at, last) = (self.at, std::mem::replace(&mut self.last, byte));
            self.at += 1;
            if quoted || self.place != Place::Start {
                continue;
            }
            if byte == b'\n' {
                // `\r\n` ends a line too.
                let end = at - usize::from(last == b'\r' && at > self.start);
                let cell = self.cell(end);
                (self.row, self.start, self.column) = (self.at, self.at, 0);
                if cell.is_some() {
                    return cell;
                }
            } else {
                let cell = Cell {
                    row: self.row,
                    column: self.column,
                    range: self.start..at,
                };
                self.start = self.at;
                self.column += 1;
                return Some(cell);
            }
        }
        None
    }
}

/// The value of `field`, as the file has it: without the quotes around it, and each `""` in them one.
pub(crate) fn value(field: &str) -> String {
    let Some(quoted) = field.strip_prefix('"') else {
        return field.to_owned();
    };
    let mut value = String::with_capacity(quoted.len());
    let mut rest = quoted;
    while let Some((before, after)) = rest.split_once('"') {
        value.push_str(before);
        match after.strip_prefix('"') {
            Some(after) => {
                value.push('"');
                rest = after;
            }
            // What follows the closing quote is the field's, though no file should have it.
            None => return value + after,
        }
    }
    value + rest
}
