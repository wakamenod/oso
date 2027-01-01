//! An item's edits besides its own (ADR 0138, Completion in the buffer, step 9b): its resolve
//! asked for when it is selected, what the resolve gives taken before the insert or after it,
//! and the lines they change said.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O; the host
//! asks the server and hands the answer back.
//!
//! - The selected item is resolved once, unless it came with its edits besides its own.
//! - The edits are kept as given, in the text of their revision, and mapped through the edits
//!   since only when the item goes in; when they no longer map, none is made, and the echo
//!   area says so.
//! - An edit that would overlap the item's own, another cursor's or another of its own is
//!   dropped, before the insert and after it alike.
//! - Edits that come once the item was inserted join the insert's undo step afterwards, as
//!   `C-x TAB`'s keys' edits do (ADR 0115), if nothing changed since: the buffer as the insert
//!   left it, and shown.
//! - If the text changed since, such as by an argument typed, they are a step of their own (ADR 0379),
//!   as the insert's is under what was typed. Only if the insert was not undone, nothing is there to
//!   redo, and none of them touches what changed since they were asked for, the item or a snippet being
//!   filled in.
//! - Otherwise none is made, and the echo area says so.
//! - An item that goes in while another's resolve is waited for is resolved after it, unless another
//!   list comes before: the server is asked about the items of its last one alone. That is said too.
//! - The lines they change out of view are said, in `*Messages*` too, by their numbers only.

use std::ops::Range;

use crate::buffer::{Buffer, BufferId, ContentId, Replacement};
use crate::selection::{OffsetEdit, SelectionSet, follow_ranges};

use super::super::super::Editor;
use super::CompletionPopup;
use super::text::moved_to;

/// The most items inserted whose resolve is waited for at once.
const AWAITED_MAX: usize = 4;

/// The most steps to undo made since an insert, for its edits to still be made.
const STEPS_SINCE_MAX: usize = 1000;

/// An item inserted before its resolve came: its answer's serial and place, the buffer, its
/// undo mark before the insert and after it, its revision then, the cursors before it, and the
/// ranges the insert's edits cover in the text it left, ascending.
#[derive(Debug, Clone)]
pub(in crate::editor) struct Inserted {
    answer: u64,
    index: usize,
    buffer: BufferId,
    began: (ContentId, u64),
    after: (ContentId, u64),
    revision: u64,
    before: SelectionSet,
    covered: Vec<Range<usize>>,
}

/// An item's edits besides its own, as given, with the revision of the text they are in.
type Given = (u64, Vec<(Range<usize>, Box<str>)>);

/// What the echo area says of edits besides an item's own that were not made.
const NOT_MADE: &str = "The completion's other edits no longer fit the text: not made";

/// And where they were never asked for, so that no one knows whether there are any.
const NOT_ASKED: &str = "Another list came before the completion's other edits, if any: not made";

impl Editor {
    /// The item the host should resolve, by its answer's serial and its place in the answer:
    /// the selected one, once, unless it came with its edits besides its own; or the one
    /// `C-M-i` inserted whole, once (ADR 0238).
    pub fn take_completion_resolve(&mut self) -> Option<(u64, usize)> {
        if let Some(inserted) = self.servers.resolve_inserted.take() {
            return Some(inserted);
        }
        let popup = self.servers.popup.as_mut()?;
        let item = popup.matched.selected_item()?;
        let known = popup.extras.get(item).is_some_and(Option::is_some);
        if known || popup.resolving == Some(item) {
            return None;
        }
        popup.resolving = Some(item);
        Some((popup.serial, item))
    }

    /// Takes the edits besides its own that the item `index` of the answer `answer` makes, in
    /// the text of `revision`: kept with it while the popup is open, or made if it was inserted,
    /// joined to the insert's undo step if nothing changed since. Returns whether the buffer changed.
    pub fn completion_resolved(
        &mut self,
        (answer, index): (u64, usize),
        revision: u64,
        extra: Vec<(Range<usize>, String)>,
    ) -> bool {
        let inserted = self.take_inserted((answer, index));
        let extra: Vec<(Range<usize>, Box<str>)> = (extra.into_iter())
            .map(|(range, text)| (range, text.into()))
            .collect();
        if let Some(popup) = self.servers.popup.as_mut()
            && popup.serial == answer
        {
            // None too, so that it is known.
            if let Some(slot) = popup.extras.get_mut(index) {
                *slot = Some((revision, extra));
            }
            return false;
        }
        if extra.is_empty() {
            return false;
        }
        inserted.is_some_and(|inserted| self.apply_late(&inserted, &(revision, extra)))
    }

    /// Takes the item `index` of the answer `answer` from those inserted whose resolve is waited for.
    fn take_inserted(&mut self, (answer, index): (u64, usize)) -> Option<Inserted> {
        let awaited = &mut self.servers.inserted;
        let at = (awaited.iter()).position(|one| (one.answer, one.index) == (answer, index))?;
        Some(awaited.remove(at))
    }

    /// Another list comes: the item inserted whose resolve is still to be asked for gets none any more,
    /// and the echo area says so.
    pub(super) fn drop_unasked(&mut self) {
        if let Some(unasked) = self.servers.resolve_inserted.take()
            && self.take_inserted(unasked).is_some()
        {
            self.message(NOT_ASKED);
        }
    }

    /// Whether the resolve of an item inserted in `buffer` is waited for, or still to be asked for, so
    /// that the host asks for no other's meanwhile, which would take its place.
    pub fn completion_resolve_awaited(&self, buffer: BufferId) -> bool {
        (self.servers.inserted.iter()).any(|inserted| inserted.buffer == buffer)
    }

    /// The resolve asked for last in `buffer` failed: no edits of an item inserted there come any more,
    /// but those of one still to be asked about.
    pub fn completion_unresolved(&mut self, buffer: BufferId) {
        let next = self.servers.resolve_inserted;
        (self.servers.inserted)
            .retain(|one| one.buffer != buffer || next == Some((one.answer, one.index)));
    }

    /// `extra` in the selected window's buffer's text now, but each that would overlap one of
    /// `covered` or another kept before it; `None` when one no longer maps, and the echo area
    /// says so.
    pub(super) fn extras_now(
        &mut self,
        extra: Option<&Given>,
        covered: &[Range<usize>],
    ) -> Option<Vec<(Range<usize>, Box<str>)>> {
        let Some((revision, extra)) = extra else {
            return Some(Vec::new());
        };
        let Some(mapped) = mapped(self.current().1, *revision, extra) else {
            self.message(NOT_MADE);
            return None;
        };
        let mut kept: Vec<(Range<usize>, Box<str>)> = Vec::with_capacity(mapped.len());
        for (range, text) in mapped {
            let clear = !covered.iter().any(|other| overlaps(&range, other))
                && !kept.iter().any(|(other, _)| overlaps(&range, other));
            if clear {
                kept.push((range, text));
            }
        }
        Some(kept)
    }

    /// Makes `extra` after what `inserted` inserted: joined to its undo step if nothing changed since,
    /// else as a step of their own if they are apart from what did; otherwise says they were not made.
    fn apply_late(&mut self, inserted: &Inserted, extra: &Given) -> bool {
        let shown = self.current().0.buffer() == inserted.buffer;
        let unchanged = self
            .buffer(inserted.buffer)
            .is_some_and(|buffer| buffer.undo_mark() == inserted.after);
        let kept = if shown && unchanged {
            self.extras_now(Some(extra), &inserted.covered)
        } else {
            let apart = shown.then(|| self.extras_apart(inserted, extra)).flatten();
            if apart.is_none() {
                self.message(NOT_MADE);
            }
            apart
        };
        let Some(kept) = kept else {
            return false;
        };
        if kept.is_empty() {
            return false;
        }
        let edits: Vec<Replacement<'_>> = (kept.iter())
            .map(|(range, text)| Replacement {
                range: range.clone(),
                text,
            })
            .collect();
        let before = self.current().1.revision();
        let applied = self.apply_edits(inserted.buffer, &edits).is_ok();
        if applied {
            // One step with the insert's, as the person made it.
            if unchanged && let Some(buffer) = self.buffer_mut(inserted.buffer) {
                buffer.join_undo_since(inserted.began, Some(inserted.before.clone()));
            }
            self.say_extra_changed(inserted.buffer, &edits, 0);
            self.note_columns();
            self.keep_moved_since(before);
        }
        applied
    }

    /// An edit of no one's typing took the selected window's buffer on from the revision `before`: where
    /// the person moved in an open list, they still have.
    fn keep_moved_since(&mut self, before: u64) {
        let now = self.current().1.revision();
        if let Some(popup) = (self.servers.popup.as_mut()).filter(|one| one.moved == Some(before)) {
            popup.moved = Some(now);
        }
        self.fit_completion_preview();
    }

    /// `extra` in the selected window's buffer's text now, which changed since `inserted` went in.
    /// `None` unless that is still in the text, nothing is there to redo, and none of `extra` touches
    /// what changed since and since it was asked for, what went in, or a snippet being filled in.
    fn extras_apart(
        &self,
        inserted: &Inserted,
        (revision, extra): &Given,
    ) -> Option<Vec<(Range<usize>, Box<str>)>> {
        let buffer = self.current().1;
        buffer.undos_to(inserted.after.0, STEPS_SINCE_MAX)?;
        if buffer.can_redo() {
            return None;
        }
        // What the server had as it was asked is no change to it, such as another item's line put in
        // at the same place.
        let since = buffer.edits_since(inserted.revision.max(*revision))?;
        let mut shift = 0isize;
        let mut taken = Vec::with_capacity(since.len() + inserted.covered.len());
        for splice in &since {
            let start = splice.start.saturating_add_signed(shift);
            taken.push(start..start + splice.new_len);
            shift += splice.new_len.cast_signed() - splice.old_len.cast_signed();
        }
        let steps: Vec<OffsetEdit> = (buffer.edits_since(inserted.revision)?.iter())
            .map(|splice| OffsetEdit {
                start: splice.start,
                old_len: splice.old_len,
                new_len: splice.new_len,
            })
            .collect();
        let mut covered = inserted.covered.clone();
        follow_ranges(&mut covered, &steps);
        taken.append(&mut covered);
        taken.extend(self.filled_in(inserted.buffer));
        let mapped = mapped(buffer, *revision, extra)?;
        let apart = |at: usize, range: &Range<usize>| {
            !taken.iter().any(|other| touch(range, other))
                && !(mapped[..at].iter()).any(|(other, _)| overlaps(range, other))
        };
        (mapped.iter().enumerate())
            .all(|(at, (range, _))| apart(at, range))
            .then_some(mapped)
    }

    /// The item `item` of `popup` went in, its edits over `covered` now, from `began` with the cursors `before`:
    /// if its resolve has not come, its edits besides its own may still come. If it was not asked for,
    /// as another's is waited for, the host asks for it next.
    pub(super) fn note_inserted(
        &mut self,
        popup: &CompletionPopup,
        item: usize,
        (began, before): (Option<(ContentId, u64)>, SelectionSet),
        mut covered: Vec<Range<usize>>,
    ) {
        let known = popup.extras.get(item).is_some_and(Option::is_some);
        let after = (self.buffer(popup.buffer)).map(|one| (one.undo_mark(), one.revision()));
        let (false, Some(began), Some((after, revision))) = (known, began, after) else {
            return;
        };
        if popup.resolving != Some(item) {
            if !self.completion_resolve_awaited(popup.buffer) {
                return;
            }
            self.servers.resolve_inserted = Some((popup.serial, item));
        }
        covered.sort_by_key(|range| (range.start, range.end));
        let awaited = &mut self.servers.inserted;
        if awaited.len() >= AWAITED_MAX {
            awaited.remove(0);
        }
        awaited.push(Inserted {
            answer: popup.serial,
            index: item,
            buffer: popup.buffer,
            began,
            after,
            revision,
            before,
            covered,
        });
    }

    /// Says which lines the edits of `edits` past the first `own` changed, as the text is now,
    /// those out of the selected window's view; in `*Messages*` too, by their numbers only.
    pub(super) fn say_extra_changed(
        &mut self,
        buffer: BufferId,
        edits: &[Replacement<'_>],
        own: usize,
    ) {
        if edits.len() <= own || self.current().0.buffer() != buffer {
            return;
        }
        let after = covered_after(edits);
        let (window, shown) = self.current();
        let view = window.shown_bytes(&shown.drawn());
        let text = shown.text();
        let mut lines: Vec<(usize, usize)> = (after.iter().skip(own))
            .filter(|range| range.start < view.start || range.end > view.end)
            .map(|range| {
                let first = text.offset_to_point(range.start).row + 1;
                // Of its last character: a line it ends with is the one it changed.
                let end = range.end.saturating_sub(1).max(range.start);
                let last = text.offset_to_point(end).row + 1;
                (first, last.max(first))
            })
            .collect();
        if lines.is_empty() {
            return;
        }
        lines.sort_unstable();
        lines.dedup();
        let single = lines.len() == 1 && lines[0].0 == lines[0].1;
        let named: Vec<String> = (lines.iter())
            .map(|&(first, last)| match first == last {
                true => first.to_string(),
                false => format!("{first}–{last}"),
            })
            .collect();
        let noun = if single { "line" } else { "lines" };
        self.message(format!(
            "The completion also changed {noun} {}",
            named.join(", ")
        ));
    }
}

/// `extra` in `buffer`'s text now, from the text of `revision`; `None` once one no longer maps.
fn mapped(
    buffer: &Buffer,
    revision: u64,
    extra: &[(Range<usize>, Box<str>)],
) -> Option<Vec<(Range<usize>, Box<str>)>> {
    (extra.iter())
        .map(|(range, text)| {
            let start = moved_to(buffer, revision, range.start)?;
            let end = moved_to(buffer, revision, range.end)?.max(start);
            Some((start..end, text.clone()))
        })
        .collect()
}

/// Whether two ranges touch: an empty one is taken to cover the place after it, so that two
/// insertions at one place, or one at an edit's start, overlap.
fn overlaps(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end.max(b.start + 1) && b.start < a.end.max(a.start + 1)
}

/// Whether two ranges overlap or meet, also an empty one at an end of another.
fn touch(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start <= b.end && b.start <= a.end
}

/// The ranges `edits`, of the text before them, cover in the text after them, in their order.
pub(super) fn covered_after(edits: &[Replacement<'_>]) -> Vec<Range<usize>> {
    let mut order: Vec<usize> = (0..edits.len()).collect();
    order.sort_by_key(|&at| edits[at].range.start);
    let mut shift = 0isize;
    let mut after = vec![0..0; edits.len()];
    for at in order {
        let edit = &edits[at];
        let start = edit.range.start.saturating_add_signed(shift);
        after[at] = start..start + edit.text.len();
        shift += edit.text.len().cast_signed() - edit.range.len().cast_signed();
    }
    after
}

#[cfg(test)]
mod late_tests;
#[cfg(test)]
mod tests;
