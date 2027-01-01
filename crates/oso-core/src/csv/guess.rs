//! Which separator a text in columns has, from how it starts (ADR 0384).
//!
//! Must not depend on: anything of the editor's; it reads the start of a text.

use super::{Separator, closing_quote, named_separator, next, without_break};

/// How much of a text's start a guess reads.
pub const GUESS_BYTES: usize = 64 << 10;

/// How many rows a guess reads.
const ROWS: usize = 20;

/// The separators in the order that decides where two fit as well: a comma is the one that other
/// files have inside their fields, in numbers and in sentences.
const ORDER: [Separator; 4] = [
    Separator::Tab,
    Separator::Semicolon,
    Separator::Bar,
    Separator::Comma,
];

/// The separator of a text that starts with `start`, which is all of it if `whole`: the one its first
/// line names, as `sep=;`, or the one that gives most of its first rows, the very first among them, the
/// same number of fields, two at least. `None` if no one does, as in prose or in a list of one column.
pub fn guess(start: &str, whole: bool) -> Option<Separator> {
    let first = start.split_inclusive('\n').next()?;
    if let Some(named) = named_separator(without_break(first)) {
        return Some(named);
    }
    let mut best = None;
    for separator in ORDER {
        let rows = agreeing(start, separator, whole);
        if rows > best.map_or(0, |(rows, _)| rows) {
            best = Some((rows, separator));
        }
    }
    best.map(|(_, separator)| separator)
}

/// How many of the first rows have as many fields as the first, if most do and it has two or more; else
/// none.
fn agreeing(start: &str, separator: Separator, whole: bool) -> usize {
    let (mut first, mut same, mut all) = (0, 0, 0);
    let mut lines = start.split_inclusive('\n');
    while all < ROWS {
        // A row that is cut off says nothing.
        let Some(fields) = row(&mut lines, separator.byte(), whole) else {
            break;
        };
        if fields == 0 {
            continue;
        }
        if all == 0 {
            first = fields;
        }
        all += 1;
        same += usize::from(fields == first);
    }
    if first > 1 && same * 2 > all { same } else { 0 }
}

/// Reads a row off `lines` and gives how many fields it has, 0 for a blank line, and 1 where more text
/// follows a closing quote, as then another separator does. `None` at the end, or
/// where the row may go on past it, unless the lines are the `whole` text.
fn row<'text>(
    lines: &mut impl Iterator<Item = &'text str>,
    separator: u8,
    whole: bool,
) -> Option<usize> {
    let (mut fields, mut quoted, mut broken) = (0, false, false);
    loop {
        let line = match lines.next() {
            Some(line) => line,
            // Its last field was never closed.
            None if quoted && whole => return Some(fields),
            None => return None,
        };
        if !line.ends_with('\n') && !whole {
            return None;
        }
        let text = without_break(line).as_bytes();
        if text.is_empty() && !quoted {
            return Some(0);
        }
        let mut at = 0;
        loop {
            if quoted || text.get(at) == Some(&b'"') {
                let from = if quoted { at } else { at + 1 };
                fields += usize::from(!quoted);
                let Some(close) = closing_quote(text, from) else {
                    quoted = true;
                    break;
                };
                quoted = false;
                at = next(text, close + 1, separator);
                broken |= at > close + 1;
            } else {
                fields += 1;
                at = next(text, at, separator);
            }
            if at == text.len() {
                return Some(if broken { 1 } else { fields });
            }
            at += 1;
        }
    }
}
