//! Inserting the completion popup's selected item (ADR 0138, step 9): what each item inserts, its
//! name alone or, for a snippet, with its stops (ADR 0379), and the edit at the cursors.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O.
//!
//! - A snippet goes in whole, to be filled in, at one cursor, by the popup's own keys and a click.
//! - Its name alone goes in with several cursors, where its opener follows already, inside a
//!   stop of a snippet being filled in, and by a key not the popup's own, after which the typing goes
//!   on. So does a function's after a C or C++ `&` that takes its address ([`super::named`]).
//! - While a snippet is filled in, `TAB` on an item that would change nothing goes on to the next
//!   stop (ADR 0379).
//! - Its lines after the first go in with the indentation of where it goes ([`super::lines`]).
//! - The closer after its last stop is one that typing it steps over (ADR 0218).

use std::ops::Range;

use super::super::super::Editor;
use super::extra::covered_after;
use super::lines::indented;
use super::text::text_of;
use super::{CompletionPopup, CompletionPopupKind, others_with_word};
use crate::buffer::{Buffer, BufferId, ContentId, EditError, Replacement};
use crate::rope::Rope;
use crate::selection::SelectionSet;

/// What an item inserts, its stops if it is a snippet, and the range it replaces as places in the
/// offsets the popup follows.
pub(super) struct Insert {
    pub(super) text: Box<str>,
    pub(super) stops: Box<[Vec<Range<usize>>]>,
    pub(super) kind: CompletionPopupKind,
    /// Its lines go in as they are.
    pub(super) as_is: bool,
    pub(super) range: Option<(usize, usize)>,
}

/// How much of an item goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// All of it.
    Whole,
    /// What its preview shows ([`Insert::shown`]).
    Shown,
    /// Its name alone, if it has one ([`Insert::has_name`]).
    Name,
}

impl Insert {
    /// Whether it is a snippet with a stop to fill in, or an end before its text's.
    fn fills(&self) -> bool {
        let end = self.text.len();
        match &*self.stops {
            [] => false,
            [last] => last.first().is_some_and(|last| *last != (end..end)),
            _ => true,
        }
    }

    /// A snippet's name: its text before the opener of its first stop, else before its first
    /// opener or stop. All of it for any other item, or with nothing before those.
    pub(super) fn name(&self) -> &str {
        if self.stops.is_empty() {
            return &self.text;
        }
        let text = &*self.text;
        let opens = |at: usize| matches!(text.as_bytes().get(at), Some(b'(' | b'<'));
        let first = (self.stops.iter().flatten())
            .map(|place| place.start)
            .min()
            .unwrap_or(text.len());
        let opener = first.checked_sub(1).filter(|&at| opens(at));
        let end = opener
            // `operator()()`.
            .or_else(|| text.strip_suffix("()").map(str::len))
            .or_else(|| text.find(['(', '<']))
            .unwrap_or(first)
            .min(first);
        let name = text.get(..end).unwrap_or(text).trim_end();
        if name.is_empty() { text } else { name }
    }

    /// What goes in by a key not the popup's own, and what the preview shows (ADR 0238): the name
    /// alone where there are stops, as the typing goes on right after it.
    pub(super) fn shown(&self) -> &str {
        if self.fills() {
            self.name()
        } else {
            &self.text
        }
    }

    /// Whether it puts in more than its name.
    pub(super) fn has_more(&self) -> bool {
        self.name().len() < self.text.len()
    }

    /// Whether the opener after its name is what `next`, the text after it, starts with already, or
    /// a `(` is.
    fn opened_by(&self, next: Option<char>) -> bool {
        let opener = (self.text.get(self.name().len()..)).and_then(|rest| rest.chars().next());
        next == Some('(') || (next == Some('<') && opener == next)
    }
}

/// The character at `offset`.
fn char_at(text: &Rope, offset: usize) -> Option<char> {
    text_of(text, offset..text.len().min(offset + 4))
        .chars()
        .next()
}

impl Editor {
    /// Inserts the popup's selected item and closes it: what the item covers replaced at the
    /// primary cursor, and the word at each other cursor whose word before it is the same, in
    /// one edit. A snippet at the only cursor goes in to be filled in (ADR 0379).
    ///
    /// # Errors
    ///
    /// The edit's [`EditError`], or `None` with no popup open or nothing selected.
    pub fn completion_popup_insert(&mut self) -> Result<(), Option<EditError>> {
        self.insert_part(Part::Whole)
    }

    /// As [`Editor::completion_popup_insert`], but while a snippet is being filled in, an item whose
    /// text is typed already only closes the popup, and the cursor goes on to the next stop
    /// (ADR 0379).
    ///
    /// # Errors
    ///
    /// Those of [`Editor::completion_popup_insert`].
    pub fn completion_popup_insert_or_next(&mut self) -> Result<(), Option<EditError>> {
        self.follow_completion_popup();
        let typed = (self.servers.popup.as_ref())
            .filter(|_| self.snippet_filling())
            .and_then(|popup| self.typed_already(popup));
        let Some((item, range)) = typed else {
            return self.completion_popup_insert();
        };
        let Some(popup) = self.servers.popup.take() else {
            return Err(None);
        };
        let (window, buffer) = self.current();
        let (began, before) = (Some(buffer.undo_mark()), window.selections.clone());
        let text = text_of(buffer.text(), range.clone());
        // Its edits besides its own, such as an added `use` line, may still come.
        let edit = Replacement { range, text: &text };
        self.note_inserted(&popup, item, (began, before), covered_after(&[edit]));
        self.free_on_the_worker(Box::new(popup));
        self.snippet_next();
        Ok(())
    }

    /// The selected item of `popup` and what it would replace, if all it would put in is there
    /// already: at the one cursor, with no edits besides its own known.
    fn typed_already(&self, popup: &CompletionPopup) -> Option<(usize, Range<usize>)> {
        let item = popup.matched.selected_item()?;
        let insert = popup.inserts.get(item)?;
        let (window, buffer) = self.current();
        let one = window.selections.len() == 1;
        let extra = popup.extras.get(item).is_some_and(Option::is_some);
        let (_, range) = self.replaced(popup, insert)?;
        let (new, fills) = self.going_in(insert, Part::Whole, &range);
        let same = one && !extra && !fills && text_of(buffer.text(), range.clone()) == new;
        same.then_some((item, range))
    }

    /// Where the word `popup` completes starts, and what `insert` replaces at the primary cursor.
    pub(super) fn replaced(
        &self,
        popup: &CompletionPopup,
        insert: &Insert,
    ) -> Option<(usize, Range<usize>)> {
        let cursor = self.window().selections.primary().cursor;
        let at = |place: usize| popup.followed.get(place).copied();
        let (ident, start) = (at(popup.ident)?, at(popup.start)?);
        let range = (insert.range)
            .and_then(|(from, to)| Some((at(from)?, at(to)?)))
            .map_or(start..cursor, |(from, to)| from..to.max(cursor));
        Some((ident, range))
    }

    /// Inserts `part` of the popup's selected item, and closes it.
    pub(super) fn insert_part(&mut self, part: Part) -> Result<(), Option<EditError>> {
        self.follow_completion_popup();
        let popup = self.servers.popup.take().ok_or(None)?;
        let result = self.insert_selected(&popup, part);
        self.free_on_the_worker(Box::new(popup));
        result
    }

    /// The text of `insert` that goes in over `range`, and whether it is a snippet to fill in there.
    pub(super) fn going_in<'a>(
        &self,
        insert: &'a Insert,
        part: Part,
        range: &Range<usize>,
    ) -> (&'a str, bool) {
        let (window, buffer) = self.current();
        let alone = window.selections.len() > 1
            || insert.opened_by(char_at(buffer.text(), range.end))
            || (part == Part::Name && insert.has_name())
            || (insert.kind == CompletionPopupKind::Function && self.takes_address(range.start))
            || (insert.fills() && self.nests_too_deep(range));
        if insert.stops.is_empty() {
            (&insert.text, false)
        } else if alone {
            (insert.name(), false)
        } else if part == Part::Shown {
            (insert.shown(), false)
        } else {
            (&insert.text, insert.fills())
        }
    }

    fn insert_selected(
        &mut self,
        popup: &CompletionPopup,
        part: Part,
    ) -> Result<(), Option<EditError>> {
        let item = popup.matched.selected_item().ok_or(None)?;
        let insert = popup.inserts.get(item).ok_or(None)?;
        let (window, buffer) = self.current();
        let text = buffer.text();
        let cursor = window.selections.primary().cursor;
        let (ident, range) = self.replaced(popup, insert).ok_or(None)?;
        let (new, fills) = self.going_in(insert, part, &range);
        // The lines of a whole item, indented as where it goes.
        let lines = (!insert.as_is && new.len() == insert.text.len())
            .then(|| indented(new, &insert.stops, self.indentation_at(range.start)))
            .flatten();
        let (new, stops) = match &lines {
            Some((text, stops)) => (text.as_str(), &stops[..]),
            None => (new, &insert.stops[..]),
        };
        let mut edits = vec![Replacement { range, text: new }];
        let word = text_of(text, ident..cursor);
        edits.extend(
            others_with_word(text, &window.selections, &word)
                .map(|range| Replacement { range, text: new }),
        );
        let id = window.buffer();
        let main: Vec<Range<usize>> = edits.iter().map(|edit| edit.range.clone()).collect();
        let extra = popup.extras.get(item).and_then(Option::as_ref);
        let Some(extra) = self.extras_now(extra, &main) else {
            return Err(None);
        };
        let began = self.buffer(id).map(Buffer::undo_mark);
        let before = self.windows[self.selected].selections.clone();
        edits.extend(extra.iter().map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        }));
        // One step to undo, with the indentation of the first stop's line, also with no command's open.
        let apart = fills && self.undo_scope.is_none();
        if apart {
            self.begin_undo_group();
        }
        let applied = self.apply_edits(id, &edits).map_err(Some);
        if applied.is_ok() {
            self.went_in(
                (popup, item),
                (began, before),
                (&edits, main.len()),
                fills.then_some(stops),
            );
        }
        if apart {
            self.end_undo_group();
        }
        applied
    }

    /// After `edits`, the first `own` of them its own, put in `popup`'s item `item`: what it leaves to
    /// do, with the snippet in `filled` started.
    fn went_in(
        &mut self,
        (popup, item): (&CompletionPopup, usize),
        from: (Option<(ContentId, u64)>, SelectionSet),
        (edits, own): (&[Replacement<'_>], usize),
        filled: Option<&[Vec<Range<usize>>]>,
    ) {
        let id = self.window().buffer();
        self.record_chosen(id, popup, item);
        self.say_extra_changed(id, edits, own);
        let mut covered = covered_after(edits);
        if let (Some(stops), Some(whole), Some(edit)) =
            (filled, covered.first().cloned(), edits.first())
        {
            let len = |editor: &Self| editor.current().1.text().len();
            let before = len(self);
            self.fill_in(whole.clone(), edit.text, stops);
            // The first stop's line may have got its indentation.
            let more = len(self).cast_signed() - before.cast_signed();
            for range in &mut covered {
                if range.start >= whole.end {
                    range.start = range.start.saturating_add_signed(more);
                }
                if range.end >= whole.end {
                    range.end = range.end.saturating_add_signed(more);
                }
            }
        }
        self.note_inserted(popup, item, from, covered);
    }

    /// Starts filling in the snippet `text`, which went in over `whole`. The closer right after its
    /// last stop but the end becomes one to step over.
    fn fill_in(&mut self, whole: Range<usize>, text: &str, stops: &[Vec<Range<usize>>]) {
        let stops: Vec<Range<usize>> = (stops.iter())
            .filter_map(|places| places.first().cloned())
            .collect();
        let last = (stops.iter().map(|stop| stop.end))
            .filter(|&end| matches!(text.as_bytes().get(end), Some(b')' | b']' | b'}')))
            .max();
        let start = whole.start;
        let id = self.window().buffer();
        // First, as the first stop's line may get its indentation.
        if let Some(last) = last {
            self.brought_closers.add(id, &[start + last]);
        }
        self.start_snippet(whole, &stops);
    }

    /// Records that the person chose `popup`'s item `item`, which went into the buffer `id`,
    /// unless that may hold secrets (ADR 0295).
    fn record_chosen(&mut self, id: BufferId, popup: &CompletionPopup, item: usize) {
        let Some(buffer) = self.buffer(id).filter(|buffer| !buffer.is_secret()) else {
            return;
        };
        let mode = buffer.mode().name();
        if let Some(label) = popup.shown.get(item) {
            self.servers.history.record(mode, label.text());
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
