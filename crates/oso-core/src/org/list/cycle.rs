//! `TAB` on an empty plain list item (ADR 0228, Org's `TAB` indentation): the levels Org
//! 9.8's `org-cycle-item-indentation` moves it through, as
//! `org-cycle-level-after-item/entry-creation` has it by default.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org's behaviour and checked against what `emacs -Q --batch` did on
//!   generated lists (`cycle/corpus.txt`, made by `cycle/corpus.el`); no Org Lisp is copied.
//! - An item is empty when nothing follows its bullet, counter, checkbox and tag up to its
//!   end. The first `TAB` moves it under the item before it, or, with none, out to its
//!   parent's level if it is the last of its sub-list; else Org says it cannot move it. The
//!   `TAB`s right after it go on in the same direction while they can, then put it back as it
//!   was, which starts the cycle over, or from there out if it went in first.
//! - Each move writes the whole list back ([`super::write`]), so other lines may change.
//! - Costs the document's length: the text is copied once, and read again once when the item
//!   is put back.

use super::list_at;
use super::write::{self, Entry, Lines, item_line, line_edits};
use crate::org::outline::Outline;
use crate::rope::Rope;

/// What Org says when an empty item has nowhere to go.
pub(crate) const CANNOT_MOVE: &str = "Cannot move item";

/// What Org says when the item would move with the whole list.
const AT_FIRST_ITEM: &str = "At first item: use S-M-<left/right> to move the whole list";

/// Where a cycle of an empty item started, as Org's `org-tab-ind-state`: its indentation and
/// its line, trimmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ItemCycle {
    ind: usize,
    line: String,
}

/// What a `TAB` on an empty item did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Moved {
    /// The edits, per changed line its changed part, in order.
    pub(crate) edits: Vec<(std::ops::Range<usize>, String)>,
    /// Where the cursors are after them, in the order given.
    pub(crate) cursors: Vec<usize>,
    /// Where the cycle started, for the next `TAB` right after this one; `None` when it starts
    /// over.
    pub(crate) state: Option<ItemCycle>,
}

/// `TAB` with the cursor `cursors[primary]` on an item's line in `outline`, a document of
/// `rope`, as `org-cycle-item-indentation`: `None` when it does nothing, as the item is not
/// empty and no cycle goes on; else the edits, or Org's error. `state` is where the cycle
/// started when the last command was a `TAB` that moved this item.
pub(crate) fn cycle_item_indentation(
    rope: &Rope,
    outline: &Outline,
    cursors: &[usize],
    primary: usize,
    state: Option<&ItemCycle>,
) -> Option<Result<Moved, &'static str>> {
    let at = *cursors.get(primary)?;
    let (mut entries, index) = read(rope, outline, at)?;
    let pos = entries[index].pos;
    let line: String = {
        let row = rope.offset_to_point(pos).row;
        rope.chunks_in_range(pos..rope.line_end(row)).collect()
    };
    if state.is_none() && !empty(rope, &line, &entries[index]) {
        return None;
    }
    let mut text: String = rope.chunks().collect();
    let original = text.clone();
    let parents = write::parents(&entries);
    let prevs = write::prevs(&entries);
    let ind = entries[index].ind;
    let (cursors, state) = match state {
        None => {
            let started = ItemCycle {
                ind,
                line: line.trim().to_owned(),
            };
            let arg = if prevs[index].is_some() {
                1
            } else if write::next(&prevs, index).is_none() && parents[index].is_some() {
                -1
            } else {
                return Some(Err(CANNOT_MOVE));
            };
            let cursors = match shift(&mut text, &mut entries, index, arg, cursors) {
                Ok(cursors) => cursors,
                Err(error) => return Some(Err(error)),
            };
            (cursors, Some(started))
        }
        Some(started) => {
            let can_outdent =
                |entries: &[Entry], parents: &[Option<usize>], prevs: &[Option<usize>]| {
                    write::next(prevs, index).is_none()
                        && !write::has_child(entries, index)
                        && parents[index].is_some()
                };
            let moved = if ind > started.ind && prevs[index].is_some() {
                Some(1)
            } else if ind < started.ind && can_outdent(&entries, &parents, &prevs) {
                Some(-1)
            } else {
                None
            };
            match moved {
                Some(arg) => match shift(&mut text, &mut entries, index, arg, cursors) {
                    Ok(cursors) => (cursors, Some(started.clone())),
                    Err(error) => return Some(Err(error)),
                },
                None => match put_back(&mut text, started, ind, pos, cursors, primary) {
                    Ok(Some(done)) => done,
                    Ok(None) => return Some(Ok(finish(&original, &text, cursors.to_vec(), None))),
                    Err(error) => return Some(Err(error)),
                },
            }
        }
    };
    Some(Ok(finish(&original, &text, cursors, state)))
}

/// Where the cursors are after a move, and the cycle's state for the next `TAB`.
type Placed = (Vec<usize>, Option<ItemCycle>);

/// Puts the item at `pos`, now indented `ind`, back as the cycle `started` found it in
/// `text`, then moves it out from there if it had gone in, else writes the list again and
/// the cycle starts over. Where the cursors are and the cycle's state; `None` if the line is
/// no longer an item's.
fn put_back(
    text: &mut String,
    started: &ItemCycle,
    ind: usize,
    pos: usize,
    cursors: &[usize],
    primary: usize,
) -> Result<Option<Placed>, &'static str> {
    let restored = format!("{}{} ", indentation(started.ind), started.line);
    let mut lines = Lines::new(text, pos, pos + 1, cursors);
    lines.rewrite(0, &restored, Some(primary));
    let cursors = lines.finish(text);
    let rope = Rope::from(text.as_str());
    let outline = Outline::new(&rope);
    let Some((mut entries, index)) = read(&rope, &outline, cursors[primary]) else {
        return Ok(None);
    };
    let parents = write::parents(&entries);
    let prevs = write::prevs(&entries);
    let outdent = ind > started.ind
        && write::next(&prevs, index).is_none()
        && !write::has_child(&entries, index)
        && parents[index].is_some();
    if outdent {
        let cursors = shift(text, &mut entries, index, -1, &cursors)?;
        return Ok(Some((cursors, Some(started.clone()))));
    }
    let old = entries.clone();
    let (start, end) = bounds(&entries);
    let mut lines = Lines::new(text, start, end, &cursors);
    write::write(&mut entries, &parents, &old, &mut lines);
    Ok(Some((lines.finish(text), None)))
}

fn finish(original: &str, text: &str, cursors: Vec<usize>, state: Option<ItemCycle>) -> Moved {
    Moved {
        edits: line_edits(original, text),
        cursors,
        state,
    }
}

/// The list's entries, as Org's list structure holds them, and which is the item whose line
/// holds `at`.
fn read(rope: &Rope, outline: &Outline, at: usize) -> Option<(Vec<Entry>, usize)> {
    let list = list_at(rope, outline, at)?;
    let entries = list
        .items
        .iter()
        .map(|item| {
            let line: String = rope.chunks_in_range(item.line.clone()).collect();
            let parts = item_line(&line);
            let text = |range: Option<std::ops::Range<usize>>| range.map(|r| line[r].to_owned());
            Entry {
                pos: item.line.start,
                ind: item.indent,
                bullet: parts
                    .as_ref()
                    .map(|parts| line[parts.bullet.clone()].to_owned())
                    .unwrap_or_default(),
                counter: text(parts.as_ref().and_then(|parts| parts.counter.clone())),
                checkbox: text(parts.as_ref().and_then(|parts| parts.checkbox.clone())),
                end: item.end,
            }
        })
        .collect();
    Some((entries, list.at))
}

/// Whether `entry`, whose first line is `line`, is empty: nothing after its bullet, counter,
/// checkbox and tag but white space, to its end.
fn empty(rope: &Rope, line: &str, entry: &Entry) -> bool {
    let Some(parts) = item_line(line) else {
        return false;
    };
    let mut end = entry.end;
    while end > entry.pos
        && rope
            .byte_at(end - 1)
            .is_some_and(|byte| matches!(byte, b' ' | b'\t' | b'\n' | b'\r'))
    {
        end -= 1;
    }
    entry.pos + parts.end >= end
}

/// From the first item's line to the list's end.
fn bounds(entries: &[Entry]) -> (usize, usize) {
    let start = entries.first().map_or(0, |entry| entry.pos);
    let end = entries.iter().map(|entry| entry.end).max().unwrap_or(start);
    (start, end.max(start + 1))
}

/// Moves item `index` alone in (`arg` 1) or out (-1) and writes the list back into `text`, as
/// `org-list-indent-item-generic`; where the cursors are after.
fn shift(
    text: &mut String,
    entries: &mut [Entry],
    index: usize,
    arg: i32,
    cursors: &[usize],
) -> Result<Vec<usize>, &'static str> {
    if index == 0 {
        return Err(AT_FIRST_ITEM);
    }
    let parents = write::parents(entries);
    let prevs = write::prevs(entries);
    let moved = if arg > 0 {
        write::indented(&parents, &prevs, index)?
    } else {
        write::outdented(entries, &parents, index)?
    };
    let old = entries.to_vec();
    let (start, end) = bounds(entries);
    let mut lines = Lines::new(text, start, end, cursors);
    write::write(entries, &moved, &old, &mut lines);
    Ok(lines.finish(text))
}

/// What Emacs's `indent-to-column` inserts from column 0 to `column`, tabs first.
fn indentation(column: usize) -> String {
    format!("{}{}", "\t".repeat(column / 8), " ".repeat(column % 8))
}

#[cfg(test)]
mod tests;
