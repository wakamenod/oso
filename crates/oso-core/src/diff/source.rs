//! Where a line of a diff comes from (ADR 0334): the file a hunk changes, on the old side or the
//! new, and the line and column there, for `diff-goto-source`.
//!
//! Must not depend on: `buffer`, `editor` or the file system: it reads a rope's lines, and the
//! host looks for the file.
//!
//! - Lines are read from the cursor outwards, at most [`MAX_WALK`] of them, each up to
//!   [`WALK_HEAD`] bytes: up to its hunk's header, counting the lines of each side above it,
//!   then up to its file's header, whose lines alone are read up to [`super::HEAD`] bytes for
//!   their paths. So a key costs a few megabytes of reading at most, however long the hunk.
//! - On a removed line the old side is meant, on any other the new; `other` takes the other.
//!   A side named `/dev/null` gives the other.

use super::{HEAD, Hunk, Side, head_of, header_path, hunk_header, is_header_line, is_hunk_line};
use crate::rope::Rope;

/// The most lines read to find a line's hunk and file.
pub const MAX_WALK: usize = 20_000;

/// The bytes of a line read on the way: a hunk's header's numbers and a header's word fit.
pub const WALK_HEAD: usize = 96;

/// A place in the file a diff changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The path as the diff names it: git's `a/` or `b/` still on, absolute or relative.
    pub path: String,
    pub side: Side,
    /// From 1.
    pub line: u64,
    /// In characters, from 0.
    pub column: usize,
}

/// The lines of a rope, read by row, three kept.
struct Heads<'a> {
    text: &'a Rope,
    last: usize,
    kept: Vec<(usize, String)>,
    read: usize,
}

impl Heads<'_> {
    /// Line `row`'s head, `""` past either end; `None` once [`MAX_WALK`] lines were read.
    fn at(&mut self, row: Option<usize>) -> Option<String> {
        let Some(row) = row.filter(|row| *row <= self.last) else {
            return Some(String::new());
        };
        if let Some((_, head)) = self.kept.iter().find(|(at, _)| *at == row) {
            return Some(head.clone());
        }
        self.read += 1;
        if self.read > MAX_WALK {
            return None;
        }
        let mut head = String::new();
        head_of(self.text, row, WALK_HEAD, &mut head);
        if self.kept.len() == 3 {
            self.kept.remove(0);
        }
        self.kept.push((row, head.clone()));
        Some(head)
    }

    /// Line `row`'s first [`HEAD`] bytes, for a path; `None` once [`MAX_WALK`] lines were read.
    fn whole(&mut self, row: usize) -> Option<String> {
        self.read += 1;
        if self.read > MAX_WALK {
            return None;
        }
        let mut head = String::new();
        head_of(self.text, row, HEAD, &mut head);
        Some(head)
    }

    fn header(&mut self, row: usize) -> Option<bool> {
        let (before, line, after) = (
            self.at(row.checked_sub(1))?,
            self.at(Some(row))?,
            self.at(Some(row + 1))?,
        );
        Some(is_header_line(&before, &line, &after))
    }
}

const TOO_FAR: &str = "Too far from a hunk's header";

/// Where line `row`, at `column`, of the diff `text` comes from; `other` for the other side. An
/// error says why it is nowhere.
pub fn source_at(text: &Rope, row: usize, column: usize, other: bool) -> Result<Source, String> {
    let mut heads = Heads {
        text,
        last: text.max_point().row,
        kept: Vec::new(),
        read: 0,
    };
    let too_far = || TOO_FAR.to_owned();
    if heads.header(row).ok_or_else(too_far)? {
        let (first, last) = header_block(&mut heads, row)?;
        let next = heads.at(Some(last + 1)).ok_or_else(too_far)?;
        let hunk = hunk_header(&next);
        let place = |side: Side| hunk.map_or(1, |hunk| start(hunk, side));
        return named(&mut heads, (first, last), other, place, 0);
    }
    let (header, hunk, above) = hunk_above(&mut heads, row)?;
    let line = heads.at(Some(row)).ok_or_else(too_far)?;
    let removed = row != header && line.starts_with('-');
    let (first, last) = file_above(&mut heads, header)?;
    let place = |side: Side| match side {
        Side::Old => start(hunk, side) + above.0,
        Side::New => start(hunk, side) + above.1,
    };
    let column = if row == header {
        0
    } else {
        column.saturating_sub(1)
    };
    let side_other = removed != other;
    named(&mut heads, (first, last), side_other, place, column)
}

/// Where a hunk starts on `side`, from 1 even for an empty side.
fn start(hunk: Hunk, side: Side) -> u64 {
    match side {
        Side::Old => hunk.old.0,
        Side::New => hunk.new.0,
    }
    .max(1)
}

/// The header of the hunk line `row` is in, the hunk, and the lines of each side between them.
fn hunk_above(heads: &mut Heads<'_>, row: usize) -> Result<(usize, Hunk, (u64, u64)), String> {
    let mut above = (0, 0);
    let mut at = row;
    let not_in = || "Not in a hunk or a file's header".to_owned();
    loop {
        let line = heads.at(Some(at)).ok_or_else(|| TOO_FAR.to_owned())?;
        if let Some(hunk) = hunk_header(&line) {
            // The cursor's line must still be the hunk's, as its counts say.
            let own = heads.at(Some(row)).ok_or_else(|| TOO_FAR.to_owned())?;
            let (old, new) = match own.as_bytes().first() {
                _ if at == row => (0, 0),
                Some(b'-') => (1, 0),
                Some(b'+') => (0, 1),
                Some(b'\\') => (0, 0),
                _ => (1, 1),
            };
            if above.0 + old > hunk.old.1 || above.1 + new > hunk.new.1 {
                return Err(not_in());
            }
            return Ok((at, hunk, above));
        }
        if !is_hunk_line(&line) {
            return Err(not_in());
        }
        if at != row {
            match line.as_bytes().first() {
                Some(b'-') => above.0 += 1,
                Some(b'+') => above.1 += 1,
                Some(b'\\') => {}
                _ => {
                    above.0 += 1;
                    above.1 += 1;
                }
            }
        }
        at = at.checked_sub(1).ok_or_else(not_in)?;
    }
}

/// The first and last rows of the header of the file whose hunk's header is at `hunk`.
fn file_above(heads: &mut Heads<'_>, hunk: usize) -> Result<(usize, usize), String> {
    let none = || "No file's header above this hunk".to_owned();
    let mut at = hunk.checked_sub(1).ok_or_else(none)?;
    loop {
        if heads.header(at).ok_or_else(|| TOO_FAR.to_owned())? {
            return header_block(heads, at);
        }
        let line = heads.at(Some(at)).ok_or_else(|| TOO_FAR.to_owned())?;
        if !is_hunk_line(&line) && hunk_header(&line).is_none() {
            return Err(none());
        }
        at = at.checked_sub(1).ok_or_else(none)?;
    }
}

/// The first and last rows of the run of header lines `row` is in.
fn header_block(heads: &mut Heads<'_>, row: usize) -> Result<(usize, usize), String> {
    let too_far = || TOO_FAR.to_owned();
    let (mut first, mut last) = (row, row);
    while first > 0 && heads.header(first - 1).ok_or_else(too_far)? {
        first -= 1;
    }
    while heads.header(last + 1).ok_or_else(too_far)? {
        last += 1;
    }
    Ok((first, last))
}

/// The source in the file the header at `block` names, on the new side but for `old`, at the
/// line `place` gives for the side taken.
fn named(
    heads: &mut Heads<'_>,
    block: (usize, usize),
    old: bool,
    place: impl Fn(Side) -> u64,
    column: usize,
) -> Result<Source, String> {
    let (mut old_path, mut new_path, mut git) = (None, None, None);
    for row in block.0..=block.1 {
        let line = heads.whole(row).ok_or_else(|| TOO_FAR.to_owned())?;
        if let Some((side, path)) = header_path(&line) {
            match side {
                Side::Old => old_path = Some(path),
                Side::New => new_path = Some(path),
            }
        } else if let Some(path) = line
            .strip_prefix("rename from ")
            .or_else(|| line.strip_prefix("copy from "))
        {
            old_path.get_or_insert_with(|| path.to_owned());
        } else if let Some(path) = line
            .strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
        {
            new_path.get_or_insert_with(|| path.to_owned());
        } else if let Some(rest) = line.strip_prefix("diff --git ") {
            git = both_halves(rest);
        }
    }
    let (old_path, new_path) = match (old_path, new_path) {
        (None, None) => (git.clone(), git),
        paths => paths,
    };
    let wanted = if old { Side::Old } else { Side::New };
    let (side, path) = match (wanted, old_path, new_path) {
        (Side::Old, Some(path), _) | (Side::New, Some(path), None) => (Side::Old, path),
        (_, _, Some(path)) => (Side::New, path),
        (_, None, None) => return Err("No file named in this file's header".to_owned()),
    };
    Ok(Source {
        line: place(side),
        path,
        side,
        column,
    })
}

/// The path of `a/PATH b/PATH`, `diff --git`'s two names, when both are the same path.
fn both_halves(rest: &str) -> Option<String> {
    let half = rest.len().checked_sub(1)? / 2;
    let (a, b) = (rest.get(..half)?, rest.get(half + 1..)?);
    let (a, b) = (a.strip_prefix("a/")?, b.strip_prefix("b/")?);
    (a == b && rest.as_bytes().get(half) == Some(&b' ')).then(|| format!("b/{b}"))
}

#[cfg(test)]
mod tests;
