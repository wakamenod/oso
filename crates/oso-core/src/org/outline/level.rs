//! `TAB` at the end of an empty heading (ADR 0228, Org's `TAB` indentation): the level Org
//! 9.8's `org-cycle-level` gives it, as `org-cycle-level-after-item/entry-creation` has it
//! by default.
//!
//! Must not depend on: `buffer`, `syntax`, `display_map` or anything that runs.
//!
//! - Written from Org's behaviour and checked against what `emacs -Q --batch` did on
//!   generated outlines (`level/corpus.txt`, made by `level/corpus.el`); no Org Lisp is
//!   copied.
//! - A heading is empty when after its stars come spaces, perhaps `TODO` or `DONE` and
//!   spaces, then only spaces and tabs; the cursor must have only those after it on the line.
//! - From the level of the heading above, or 0 at the top: the first heading goes to level 1;
//!   one at the level above goes a level down; under a top-level heading it goes to level 1;
//!   at level 1 it goes back to the level above; above that level it goes a level up; below
//!   it, to one level above it. So `TAB`s in a row go round the levels that make sense there.
//! - The stars and the space after them are replaced, unless the level stays, when nothing
//!   changes; a cursor inside them goes to the line's start, one after them moves with the
//!   text, and one right after the stars or `TODO` or `DONE` steps over the space after them,
//!   as Org's `org-fix-position-after-promote`.

use std::ops::Range;

use super::Outline;
use crate::rope::Rope;

/// The default TODO keywords, as Org's `org-todo-keywords` gives them.
const KEYWORDS: [&str; 2] = ["TODO", "DONE"];

/// What `TAB` at an empty heading's end does: replace `range`, the stars and the space after
/// them, with `text`, and put the cursor at `cursor`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LevelChange {
    pub(crate) range: Range<usize>,
    pub(crate) text: String,
    pub(crate) cursor: usize,
}

/// `TAB` with the cursor at `at` in `outline`, a document of `rope`, as `org-cycle-level`:
/// the change of level if `at` is at the end of an empty heading, else `None`.
pub(crate) fn cycle_level(rope: &Rope, outline: &Outline, at: usize) -> Option<LevelChange> {
    let index = outline
        .headings
        .partition_point(|heading| heading.line.start <= at)
        .checked_sub(1)?;
    let heading = &outline.headings[index];
    if at > heading.line.end {
        return None;
    }
    let line: String = rope.chunks_in_range(heading.line.clone()).collect();
    let level = heading.level;
    let rest = &line[level..];
    let keyword_end = empty_title(rest)?;
    // Only spaces and tabs after the cursor.
    let after = &line[at - heading.line.start..];
    if !after.bytes().all(|byte| byte == b' ' || byte == b'\t') {
        return None;
    }
    let previous = index
        .checked_sub(1)
        .map_or(0, |i| outline.headings[i].level);
    let new = match previous {
        0 => 1,
        _ if previous == level => level + 1,
        1 => 1,
        _ if level == 1 => previous,
        _ if level < previous => level - 1,
        _ => previous - 1,
    };
    let start = heading.line.start;
    // No star changes when the level stays, as Org promotes no times then.
    let (range, text) = if new == level {
        (start..start, String::new())
    } else {
        (start..start + level + 1, format!("{} ", "*".repeat(new)))
    };
    // The cursor through the replacement, as Emacs moves a marker.
    let mut cursor = if at >= range.end {
        at + text.len() - range.len()
    } else if at > start {
        start
    } else {
        at
    };
    // Right after the stars or the keyword, it steps over the space after them, as Org does
    // after each promotion or demotion, and only then. The line
    // keeps all it had after the first space, so `rest` holds in the new line from `new` on.
    let stars_end = start + new;
    let after_keyword = keyword_end.map(|end| stars_end + end);
    if new != level
        && (cursor == stars_end || Some(cursor) == after_keyword)
        && rest.as_bytes().get(cursor - stars_end) == Some(&b' ')
    {
        cursor += 1;
    }
    Some(LevelChange {
        range,
        text,
        cursor,
    })
}

/// Whether `rest`, a heading's line after its stars, has no title, as Org's
/// `org-todo-line-regexp` reads it: `Some` with where its keyword ends in `rest`, if it has
/// one, if it is empty; `None` if it has a title.
fn empty_title(rest: &str) -> Option<Option<usize>> {
    let spaces = rest.len() - rest.trim_start_matches(' ').len();
    if spaces == 0 {
        return None;
    }
    let after = &rest[spaces..];
    let blank = |text: &str| text.bytes().all(|byte| byte == b' ' || byte == b'\t');
    // A keyword, then at least one space, then only blanks.
    for keyword in KEYWORDS {
        if let Some(tail) = after.strip_prefix(keyword)
            && tail.starts_with(' ')
            && blank(tail)
        {
            return Some(Some(spaces + keyword.len()));
        }
    }
    blank(after).then_some(None)
}

#[cfg(test)]
mod tests;
