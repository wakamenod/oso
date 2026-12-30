//! Inserting the completion popup's selected item (ADR 0138, step 9): what each item inserts, its
//! name alone or, for a snippet, with its stops (ADR 0379), and the edit at the cursors.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O.
//!
//! - A snippet goes in whole, to be filled in, at one cursor, by the popup's own keys and a click.
//! - Its name alone goes in with several cursors, where its opener follows already, inside a
//!   stop of a snippet being filled in, and by a key not the popup's own, after which the typing goes
//!   on.
//! - While a snippet is filled in, `TAB` on an item that would change nothing goes on to the next
//!   stop (ADR 0379).
//! - The closer after its last stop is one that typing it steps over (ADR 0218).

use std::ops::Range;

use super::super::super::Editor;
use super::extra::covered_after;
use super::text::text_of;
use super::{CompletionPopup, others_with_word};
use crate::buffer::{Buffer, BufferId, EditError, Replacement};
use crate::rope::Rope;

/// What an item inserts, its stops if it is a snippet, and the range it replaces as places in the
/// offsets the popup follows.
pub(super) struct Insert {
    pub(super) text: Box<str>,
    pub(super) stops: Box<[Vec<Range<usize>>]>,
    pub(super) range: Option<(usize, usize)>,
}

/// How much of an item goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// All of it.
    Whole,
    /// What its preview shows ([`Insert::shown`]).
    Shown,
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
        self.note_inserted(&popup, item, (began, before), &[edit]);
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
        let (new, fills) = self.going_in(insert, Part::Whole, range.end);
        let same = one && !extra && !fills && text_of(buffer.text(), range.clone()) == new;
        same.then_some((item, range))
    }

    /// Where the word `popup` completes starts, and what `insert` replaces at the primary cursor.
    fn replaced(&self, popup: &CompletionPopup, insert: &Insert) -> Option<(usize, Range<usize>)> {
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

    /// The text of `insert` that goes in where the text after it starts at `to`, and whether it is
    /// a snippet to fill in there.
    fn going_in<'a>(&self, insert: &'a Insert, part: Part, to: usize) -> (&'a str, bool) {
        let (window, buffer) = self.current();
        let alone = window.selections.len() > 1
            || insert.opened_by(char_at(buffer.text(), to))
            || (insert.fills() && self.snippet_filling());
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
        let (new, fills) = self.going_in(insert, part, range.end);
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
        self.apply_edits(id, &edits).map_err(Some)?;
        self.record_chosen(id, popup, item);
        self.say_extra_changed(id, &edits, main.len());
        self.note_inserted(popup, item, (began, before), &edits);
        if let (true, Some(whole)) = (fills, covered_after(&edits).into_iter().next()) {
            self.fill_in(whole, insert);
        }
        Ok(())
    }

    /// Starts filling in `insert`, which went in over `whole`. The closer right after its last stop
    /// but the end becomes one to step over.
    fn fill_in(&mut self, whole: Range<usize>, insert: &Insert) {
        let stops: Vec<Range<usize>> = (insert.stops.iter())
            .filter_map(|places| places.first().cloned())
            .collect();
        let last = (stops.iter().map(|stop| stop.end))
            .filter(|&end| matches!(insert.text.as_bytes().get(end), Some(b')' | b']' | b'}')))
            .max();
        let start = whole.start;
        let id = self.window().buffer();
        self.start_snippet(whole, &stops);
        if let Some(last) = last {
            self.brought_closers.add(id, &[start + last]);
        }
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
mod tests;
