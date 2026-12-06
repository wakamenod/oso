//! A plain list's structure as Org 9.8's list functions hold it (ADR 0228, Org's `TAB`
//! indentation): each item's position, indentation, bullet, counter, checkbox and end, which
//! items are parents and siblings, and where an item goes when it is indented or outdented
//! alone, as `org-list-indent-item-generic` moves it.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org's behaviour and checked against what `emacs -Q --batch` did
//!   (`../cycle/corpus.txt`); no Org Lisp is copied.
//! - Costs a pass over the items for each answer, with a map where Org searches the list.

use std::collections::HashMap;
use std::ops::Range;

/// An item as Org's list structure holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// Where its line starts.
    pub(crate) pos: usize,
    /// The column its bullet starts at.
    pub(crate) ind: usize,
    /// Its bullet with the white space after it.
    pub(crate) bullet: String,
    /// The value of its `[@N]` counter, if it has one.
    pub(crate) counter: Option<String>,
    /// Its checkbox, `[ ]`, `[X]` or `[-]`, if it has one.
    pub(crate) checkbox: Option<String>,
    /// Where it ends.
    pub(crate) end: usize,
}

/// What an item's first line holds, as Org's `org-list-full-item-re` reads it, as byte
/// ranges in the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ItemLine {
    /// The bullet with the white space after it.
    pub(crate) bullet: Range<usize>,
    /// The counter's value, inside `[@` and `]`.
    pub(crate) counter: Option<Range<usize>>,
    /// The checkbox, `[` to `]`.
    pub(crate) checkbox: Option<Range<usize>>,
    /// Where the bullet, counter, checkbox and tag end.
    pub(crate) end: usize,
}

/// Reads an item's first line as `org-list-full-item-re` does; `None` if it has no bullet.
pub(crate) fn item_line(line: &str) -> Option<ItemLine> {
    let bytes = line.as_bytes();
    let blank = |byte: u8| byte == b' ' || byte == b'\t';
    let start = bytes.iter().take_while(|&&byte| blank(byte)).count();
    // The bullet: `-`, `+`, `*`, or digits or a letter and `.` or `)`.
    let mut at = start;
    match bytes.get(at) {
        Some(b'-' | b'+' | b'*') => at += 1,
        Some(byte) if byte.is_ascii_digit() => {
            at += bytes[at..]
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            if !matches!(bytes.get(at), Some(b'.' | b')')) {
                return None;
            }
            at += 1;
        }
        Some(byte)
            if byte.is_ascii_alphabetic() && matches!(bytes.get(at + 1), Some(b'.' | b')')) =>
        {
            at += 2;
        }
        _ => return None,
    }
    let spaces = bytes[at..].iter().take_while(|&&byte| blank(byte)).count();
    if spaces == 0 && at < bytes.len() {
        return None;
    }
    at += spaces;
    let bullet = start..at;
    // `[@N]` or `[@start:N]`, then blanks.
    let mut counter = None;
    if let Some(tail) = line[at..].strip_prefix("[@") {
        let tail_at = at + 2;
        let value_at = tail_at + if tail.starts_with("start:") { 6 } else { 0 };
        let value = &line[value_at..];
        let digits = value.bytes().take_while(u8::is_ascii_digit).count();
        let length = if digits > 0 {
            digits
        } else {
            usize::from(
                value
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphabetic),
            )
        };
        if length > 0 && line.as_bytes().get(value_at + length) == Some(&b']') {
            counter = Some(value_at..value_at + length);
            at = value_at + length + 1;
            at += bytes[at..].iter().take_while(|&&byte| blank(byte)).count();
        }
    }
    // `[ ]`, `[X]` or `[-]`, then blanks or the line's end.
    let mut checkbox = None;
    if bytes.get(at) == Some(&b'[')
        && matches!(bytes.get(at + 1), Some(b' ' | b'X' | b'-'))
        && bytes.get(at + 2) == Some(&b']')
        && bytes.get(at + 3).is_none_or(|&byte| blank(byte))
    {
        checkbox = Some(at..at + 3);
        at += 3;
        at += bytes[at..].iter().take_while(|&&byte| blank(byte)).count();
    }
    // A description's tag: text, blanks, `::`, then blanks or the line's end; the last `::`.
    let mut end = at;
    let mut search = line.len();
    while let Some(found) = line[at..search].rfind("::") {
        let colons = at + found;
        let before = colons > at && blank(bytes[colons - 1]);
        let after = bytes.get(colons + 2).is_none_or(|&byte| blank(byte));
        if before && after {
            end = colons + 2;
            end += bytes[end..].iter().take_while(|&&byte| blank(byte)).count();
            break;
        }
        search = colons;
    }
    Some(ItemLine {
        bullet,
        counter,
        checkbox,
        end,
    })
}

/// The parent of each entry, as `org-list-parents-alist` reads the indentations.
pub(crate) fn parents(entries: &[Entry]) -> Vec<Option<usize>> {
    let Some(first) = entries.first() else {
        return Vec::new();
    };
    // The open sub-lists, innermost last: (indentation, parent).
    let mut open: Vec<(usize, Option<usize>)> = vec![(first.ind, None)];
    let mut parents = vec![None];
    for (index, entry) in entries.iter().enumerate().skip(1) {
        let (last, parent) = open.last().copied().unwrap_or((entry.ind, None));
        let parent = if last > entry.ind {
            while open.last().is_some_and(|&(ind, _)| ind > entry.ind) {
                open.pop();
            }
            if open.is_empty() {
                open.push((entry.ind, None));
            }
            open.last().and_then(|&(_, parent)| parent)
        } else if last < entry.ind {
            open.push((entry.ind, Some(index - 1)));
            Some(index - 1)
        } else {
            parent
        };
        parents.push(parent);
    }
    parents
}

/// The item before each entry in its sub-list: the first whose end is where it starts.
pub(crate) fn prevs(entries: &[Entry]) -> Vec<Option<usize>> {
    let mut ending: HashMap<usize, usize> = HashMap::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        ending.entry(entry.end).or_insert(index);
    }
    entries
        .iter()
        .map(|entry| ending.get(&entry.pos).copied())
        .collect()
}

/// The item after entry `index` in its sub-list.
pub(crate) fn next(prevs: &[Option<usize>], index: usize) -> Option<usize> {
    prevs.iter().position(|&prev| prev == Some(index))
}

/// Whether entry `index` has a child: the next entry, indented more.
pub(crate) fn has_child(entries: &[Entry], index: usize) -> bool {
    entries
        .get(index + 1)
        .is_some_and(|next| next.ind > entries[index].ind)
}

/// Why an item cannot move, in Org's words.
pub(crate) const CANNOT_INDENT_FIRST: &str = "Cannot indent the first item of a list";
pub(crate) const CANNOT_OUTDENT_TOP: &str = "Cannot outdent top-level items";
pub(crate) const CANNOT_OUTDENT_CHILDREN: &str = "Cannot outdent an item without its children";

/// The parents after entry `index` alone moves under the item before it, as
/// `org-list-struct-indent` reparents it.
pub(crate) fn indented(
    parents: &[Option<usize>],
    prevs: &[Option<usize>],
    index: usize,
) -> Result<Vec<Option<usize>>, &'static str> {
    let Some(prev) = prevs[index] else {
        return Err(CANNOT_INDENT_FIRST);
    };
    Ok(parents
        .iter()
        .enumerate()
        .map(|(item, &parent)| match item {
            _ if item < index => parent,
            _ if item == index => Some(prev),
            // Its children go with the item before it.
            _ if parent == Some(index) => Some(prev),
            _ => parent,
        })
        .collect())
}

/// The parents after entry `index` alone moves out to its parent's level, as
/// `org-list-struct-outdent` reparents it.
pub(crate) fn outdented(
    entries: &[Entry],
    parents: &[Option<usize>],
    index: usize,
) -> Result<Vec<Option<usize>>, &'static str> {
    if has_child(entries, index) {
        return Err(CANNOT_OUTDENT_CHILDREN);
    }
    let Some(parent) = parents[index] else {
        return Err(CANNOT_OUTDENT_TOP);
    };
    Ok(parents
        .iter()
        .enumerate()
        .map(|(item, &old)| match item {
            _ if item < index => old,
            _ if item == index => parents[parent],
            // Its parent's later children become its own.
            _ if old == Some(parent) => Some(index),
            _ => old,
        })
        .collect())
}
