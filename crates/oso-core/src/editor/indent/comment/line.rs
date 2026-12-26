//! What one line's text says of its comment (ADR 0224): whether it is commented, what
//! uncommenting it removes, where a marker goes in its indentation, and where its own comment
//! starts and ends.
//!
//! Must not depend on: `command` or `keymap`; it reads a rope.

use std::ops::Range;

use super::super::leads::Lead;
use super::Markers;
use crate::display_map::TabWidth;
use crate::motion::WalkBudget;
use crate::rope::Rope;
use crate::sexp::{self, Literal, Syntax};

/// The rows `count` lines from `row` take, of rows up to `last`, and the row the cursor goes to
/// after them: past `last` for the end of the text.
pub(super) fn lines_from(row: usize, count: isize, last: usize) -> (Range<usize>, Option<usize>) {
    let n = count.unsigned_abs();
    match count {
        0 => (row..row, None),
        1.. => {
            let end = row.saturating_add(n).min(last + 1);
            (row..end, Some(row.saturating_add(n)))
        }
        _ => {
            let start = (row + 1).saturating_sub(n);
            (start..row + 1, Some(start.saturating_sub(1)))
        }
    }
}

/// Whether `rope` holds `text` at `at`.
fn holds(rope: &Rope, at: usize, text: &str) -> bool {
    (text.bytes().enumerate()).all(|(index, byte)| rope.byte_at(at + index) == Some(byte))
}

/// Whether `lead`'s line, which has text, is commented: its text starts with the comment's
/// start, and for a block comment, ends with its end. The scan noted the text's first and last
/// bytes, so a line that cannot be is told with no read.
pub(super) fn commented(rope: &Rope, lead: &Lead, markers: Markers) -> bool {
    let text = lead.start + lead.bytes;
    let both = markers.start.len() + markers.end.len();
    lead.first == markers.start.bytes().next()
        && (!markers.block() || lead.last == markers.end.bytes().last())
        && holds(rope, text, markers.start)
        && (!markers.block()
            || (lead.text_end >= text + both
                && holds(rope, lead.text_end - markers.end.len(), markers.end)))
}

/// What uncommenting `lead`'s line removes: its comment's start and one space after it, and
/// for a block comment, one space before its end and the end. None if it is not commented.
pub(super) fn uncommented(rope: &Rope, lead: &Lead, markers: Markers) -> Vec<Range<usize>> {
    if !commented(rope, lead, markers) {
        return Vec::new();
    }
    let text = lead.start + lead.bytes;
    let mut after = text + markers.start.len();
    let body_end = lead.text_end - markers.end.len();
    if after < body_end && rope.byte_at(after) == Some(b' ') {
        after += 1;
    }
    let mut ranges = Vec::with_capacity(2);
    ranges.push(text..after);
    if markers.block() {
        let mut before = body_end;
        if before > after && rope.byte_at(before - 1) == Some(b' ') {
            before -= 1;
        }
        ranges.push(before..lead.text_end);
    }
    ranges
}

/// Where in `lead`'s indentation column `least` is, which it reaches: before a tab that passes
/// it, so that the tab is kept.
pub(super) fn column_offset(rope: &Rope, lead: &Lead, least: usize, tab_width: TabWidth) -> usize {
    if lead.spaces {
        return lead.start + least;
    }
    let mut column = 0;
    let mut at = lead.start;
    let blanks = rope.chunks_in_range(lead.start..lead.start + lead.bytes);
    for byte in blanks.flat_map(str::bytes) {
        if column >= least {
            break;
        }
        let next = if byte == b'\t' {
            tab_width.next_stop(column)
        } else {
            column + 1
        };
        if next > least {
            break;
        }
        column = next;
        at += 1;
    }
    at
}

/// Where the comment of `lead`'s line starts: the first comment start in its text that starts a
/// comment as `syntax` reads it. With `unread`, for Markdown, whose lexer knows no comments, it is
/// the first one outside inline code. The text is read in one pass; past `budget`, as `syntax`
/// tells no comment, none is found.
pub(super) fn find_comment(
    rope: &Rope,
    syntax: &Syntax<'_>,
    lead: &Lead,
    markers: Markers,
    unread: bool,
    budget: &mut WalkBudget,
) -> Option<usize> {
    let from = lead.start + lead.bytes;
    find_in(rope, from..lead.text_end, markers.start, |at| {
        let held = sexp::literal_at(syntax, at + 1, budget);
        // Past the budget `syntax` tells nothing, so no marker is a comment's, Markdown's either.
        let read = !budget.is_spent();
        if held == Some(Literal::Comment) || (unread && read && held != Some(Literal::Str)) {
            return Some(true);
        }
        read.then_some(false)
    })
}

/// Where the comment that starts at `at` on `lead`'s line ends: a block comment's end on the
/// line, or the line's end, its trailing blanks included.
pub(super) fn comment_end(rope: &Rope, lead: &Lead, at: usize, markers: Markers) -> usize {
    let line_end = rope.line_end(lead.row);
    if !markers.block() {
        return line_end;
    }
    let body = at + markers.start.len()..lead.text_end;
    find_in(rope, body, markers.end, |_| Some(true)).map_or(line_end, |end| end + markers.end.len())
}

/// The first place in `range` of `rope` where `needle`, of at most four bytes, is and `found`
/// says yes to, read in one pass: `found` says no to read on, and nothing to stop.
fn find_in(
    rope: &Rope,
    range: Range<usize>,
    needle: &str,
    mut found: impl FnMut(usize) -> Option<bool>,
) -> Option<usize> {
    let needle = needle.as_bytes();
    let (len, last) = (needle.len(), *needle.last()?);
    if len > 4 {
        return None;
    }
    // The last four bytes read, the newest last.
    let mut window = [0u8; 4];
    let mut at = range.start;
    for byte in rope.chunks_in_range(range.clone()).flat_map(str::bytes) {
        window.copy_within(1.., 0);
        window[3] = byte;
        at += 1;
        if byte == last && at - range.start >= len && window[4 - len..] == *needle {
            match found(at - len) {
                Some(true) => return Some(at - len),
                Some(false) => {}
                None => return None,
            }
        }
    }
    None
}
