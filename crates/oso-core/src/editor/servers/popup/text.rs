//! The text the completion popup reads (ADR 0138, step 9): the identifier before the cursor,
//! the other cursors' words like it, what of a name with a `-` is before it, a range's text, compared where it lies, an offset moved
//! through the edits since a revision, and a row's text as it shows.
//!
//! Must not depend on: `command`, `keymap` or the host.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::buffer::Buffer;
use crate::rope::Rope;
use crate::selection::{OffsetEdit, SelectionSet, follow_sorted};
use crate::sum_tree::Bias;

use super::{SHOWN_BYTES_MAX, WORD_BYTES_MAX};

/// The most parts of a name with a `-` in it looked at.
const NAME_PARTS_MAX: usize = 16;

/// `offset` in `buffer`'s text at `revision` moved through its edits since, as the cursors
/// move; `None` once its log no longer reaches back there.
pub(super) fn moved_to(buffer: &Buffer, revision: u64, offset: usize) -> Option<usize> {
    let len = buffer.text().len();
    if buffer.revision() == revision {
        return Some(offset.min(len));
    }
    let mut edits: Vec<OffsetEdit> = (buffer.edits_since(revision)?.iter())
        .map(|splice| OffsetEdit {
            start: splice.start,
            old_len: splice.old_len,
            new_len: splice.new_len,
        })
        .collect();
    edits.sort_unstable_by_key(|edit| edit.start);
    let mut moved = [offset];
    follow_sorted(&mut moved, &edits, Bias::Left);
    Some(moved[0].min(len))
}

/// `text` as a row shows it: its runs of blanks as one, at most [`SHOWN_BYTES_MAX`] of it, cut
/// at a character.
pub(super) fn shown_text(text: &str) -> Box<str> {
    let mut shown = String::with_capacity(text.len().min(SHOWN_BYTES_MAX));
    for word in text.split_whitespace() {
        if shown.len() >= SHOWN_BYTES_MAX {
            break;
        }
        if !shown.is_empty() {
            shown.push(' ');
        }
        shown.push_str(word);
    }
    if shown.len() > SHOWN_BYTES_MAX {
        let end = shown.floor_char_boundary(SHOWN_BYTES_MAX);
        shown.truncate(end);
    }
    shown.into()
}

/// The text of `range`, at most [`WORD_BYTES_MAX`] of it.
pub(super) fn text_of(text: &Rope, range: Range<usize>) -> String {
    let start = text.clip_offset(range.start.min(range.end), Bias::Left);
    let end = text.clip_offset(range.end.min(start + WORD_BYTES_MAX), Bias::Left);
    let mut word = String::with_capacity(end - start);
    for chunk in text.chunks_in_range(start..end) {
        word.push_str(chunk);
    }
    word
}

/// Whether the text of `range` is `word`, compared where it lies.
pub(super) fn text_is(text: &Rope, range: Range<usize>, word: &str) -> bool {
    if range.len() != word.len() {
        return false;
    }
    let mut rest = word.as_bytes();
    for chunk in text.chunks_in_range(range) {
        let Some(tail) = rest.strip_prefix(chunk.as_bytes()) else {
            return false;
        };
        rest = tail;
    }
    rest.is_empty()
}

/// The words before the cursors other than the primary that are `word`, whole: where the
/// popup's insert goes at them too (ADR 0138, Q21).
pub(super) fn others_with_word<'a>(
    text: &'a Rope,
    selections: &'a SelectionSet,
    word: &'a str,
) -> impl Iterator<Item = Range<usize>> + 'a {
    let primary = selections.primary_index();
    let cursors = selections.as_slice().iter().enumerate();
    cursors.filter_map(move |(index, selection)| {
        let at = selection.cursor;
        if index == primary || word.is_empty() || at < word.len() {
            return None;
        }
        let before = at - word.len();
        (text_is(text, before..at, word) && word_start(text, at) == before).then_some(before..at)
    })
}

/// How much of `name` is typed before the word, `before` being the line up to there: the `if-` of `if-else`
/// after `if-e`, as a `-` ends a word. Nothing where `before` only ends like it, as in `elif-`.
pub(super) fn typed_before(name: &str, before: &str) -> usize {
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    let named = name.find(|c| !in_word(c) && c != '-').unwrap_or(name.len());
    let starts = |&end: &usize| {
        before.strip_suffix(&name[..end]).is_some_and(|rest| {
            name.starts_with('-') || !rest.ends_with(|c| in_word(c) || c == '-')
        })
    };
    let ends = name[..named].rmatch_indices('-').map(|(at, _)| at + 1);
    ends.take(NAME_PARTS_MAX).find(starts).unwrap_or(0)
}

/// `word`, a cursor's, with `lead` before it too if it is there and no other cursor is in it.
pub(super) fn with_lead(
    text: &Rope,
    selections: &SelectionSet,
    lead: &str,
    word: Range<usize>,
) -> Range<usize> {
    let Some(start) = word.start.checked_sub(lead.len()) else {
        return word;
    };
    let cursors = selections.as_slice();
    let before = cursors.partition_point(|selection| selection.cursor < word.end);
    let free = (before.checked_sub(1)).is_none_or(|before| cursors[before].cursor <= start);
    if free && text_is(text, start..word.start, lead) {
        start..word.end
    } else {
        word
    }
}

/// Whether the text of `range` holds `c`.
pub(super) fn text_holds(text: &Rope, range: Range<usize>, c: char) -> bool {
    text.chunks_in_range(range).any(|chunk| chunk.contains(c))
}

/// Where the identifier before `cursor` starts: whole grapheme clusters whose first character
/// is alphanumeric or `_`, within [`WORD_BYTES_MAX`] and the cursor's line.
pub(super) fn word_start(text: &Rope, cursor: usize) -> usize {
    let line = text.line_start(text.offset_to_point(cursor).row);
    let from = line.max(cursor.saturating_sub(WORD_BYTES_MAX));
    let before = text_of(text, from..cursor);
    let kept: usize = before
        .graphemes(true)
        .rev()
        .take_while(|cluster| {
            cluster
                .chars()
                .next()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
        })
        .map(str::len)
        .sum();
    cursor - kept
}
