//! Where a line a list found stands now in its file's text (ADR 0368, "Finding the place again").
//!
//! Must not depend on: the editor's state, or the host's threads or I/O; these are functions over a
//! text, which a host's thread runs, as they go over all of it.
//!
//! - With the text the search read, the line's number and its text must agree.
//! - With any other text, the line and the ones before and after it must stand there exactly once;
//!   its number counts for nothing.
//! - The lines before and after are kept as keyed hashes, so a list holds no text it does not show.
//!   The line's own text is always compared whole.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{BuildHasher, RandomState};

use crate::rope::Rope;

/// Hashes lines with a key drawn for this process.
#[derive(Clone, Default)]
pub struct LineHasher(RandomState);

/// A line's hash, by one [`LineHasher`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineHash(u64);

impl LineHasher {
    /// The hash of `line`, with no `\n`. A `\r` at its end is its line break's and does not count.
    pub fn of(&self, line: &[u8]) -> LineHash {
        LineHash(self.0.hash_one(line.strip_suffix(b"\r").unwrap_or(line)))
    }
}

/// The lines before and after a line: `None` where the text begins or ends. The empty line after a
/// text's last line break is none, so a line break added at the end changes nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Neighbours {
    pub before: Option<LineHash>,
    pub after: Option<LineHash>,
}

/// A changed line of a list to find: its number from 1 and its text as found, what it is to read,
/// and the lines around it.
pub(in crate::editor) struct Sought<'a> {
    pub(in crate::editor) line: usize,
    pub(in crate::editor) found: Cow<'a, str>,
    pub(in crate::editor) typed: Cow<'a, str>,
    pub(in crate::editor) near: Neighbours,
}

/// Where a line sought stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Placed {
    /// On this line of the text, from 0.
    At(usize),
    /// It reads as typed already.
    Done,
    /// It stands nowhere as it was found.
    Changed,
    /// It stands there more than once, or two lines sought stand at one place.
    Twice,
}

/// Where each of `sought` stands in `text`, which is the one the search read if `same`. Linear in
/// the text unless it is the same.
pub(in crate::editor) fn places(
    text: &Rope,
    hasher: &LineHasher,
    same: bool,
    sought: &[Sought<'_>],
) -> Vec<Placed> {
    if same {
        return sought.iter().map(|line| by_number(text, line)).collect();
    }
    let mut wanted: HashMap<&str, Vec<usize>> = HashMap::new();
    for (index, line) in sought.iter().enumerate() {
        wanted.entry(&line.found).or_default().push(index);
        if line.typed != line.found {
            wanted.entry(&line.typed).or_default().push(index);
        }
    }
    // Of each line: where it stands as found, how often, and how often as typed.
    let mut seen = vec![(0, 0_usize, 0_usize); sought.len()];
    let mut lines = text.lines().enumerate().peekable();
    let mut before = None;
    while let Some((row, line)) = lines.next() {
        let next = lines.peek().map(|(_, next)| next);
        // The empty line after the last line break.
        if next.is_none() && line.is_empty() && row > 0 {
            break;
        }
        if let Some(indexes) = wanted.get(&*line) {
            let ends = next.is_none_or(|next| next.is_empty() && row + 2 == text.line_count());
            let near = Neighbours {
                before,
                after: next
                    .filter(|_| !ends)
                    .map(|next| hasher.of(next.as_bytes())),
            };
            for &index in indexes.iter().filter(|&&index| sought[index].near == near) {
                let (at, found, typed) = &mut seen[index];
                if *sought[index].found == *line {
                    *at = row;
                    *found += 1;
                } else {
                    *typed += 1;
                }
            }
        }
        before = Some(hasher.of(line.as_bytes()));
    }
    let mut taken: HashMap<usize, usize> = HashMap::new();
    for (row, found, _) in &seen {
        if *found == 1 {
            *taken.entry(*row).or_default() += 1;
        }
    }
    (seen.iter())
        .map(|&(row, found, typed)| match (found, typed) {
            (1, _) if taken.get(&row) == Some(&1) => Placed::At(row),
            (0, 0) => Placed::Changed,
            (0, 1) => Placed::Done,
            _ => Placed::Twice,
        })
        .collect()
}

/// The line of its number, if it reads as found.
fn by_number(text: &Rope, line: &Sought<'_>) -> Placed {
    let Some(row) = line
        .line
        .checked_sub(1)
        .filter(|row| *row < text.line_count())
    else {
        return Placed::Changed;
    };
    if *line_text(text, row) == *line.found {
        Placed::At(row)
    } else {
        Placed::Changed
    }
}

/// The text of the line `row`, from 0, with no line break.
pub(in crate::editor) fn line_text(text: &Rope, row: usize) -> String {
    let range = text.line_start(row)..text.line_end(row);
    text.chunks_in_range(range).collect()
}

/// What stands around the line `row` of `text`, from 0.
pub(in crate::editor) fn neighbours(text: &Rope, hasher: &LineHasher, row: usize) -> Neighbours {
    let of = |row: usize| hasher.of(line_text(text, row).as_bytes());
    let last = text.line_count() - 1;
    let after = (row < last).then(|| row + 1);
    Neighbours {
        before: row.checked_sub(1).map(of),
        after: (after.filter(|&after| after < last || text.line_len(last) > 0)).map(of),
    }
}

#[cfg(test)]
mod tests;
