//! Inserting the completion popup's selected item (ADR 0138, step 9): what each item inserts, its
//! name alone or, for a snippet, with its stops (ADR 0379), and the edit at the cursors.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O.
//!
//! - A snippet goes in whole, to be filled in, by the popup's own keys and a click, at each cursor
//!   that has the word.
//! - Its name alone goes in where its opener follows one of those already, too deep inside other
//!   snippets being filled in, at too many cursors, and by a key not the popup's own, after which the typing goes
//!   on. So does a function's after a C or C++ `&` that takes its address ([`super::named`]).
//! - While a snippet is filled in, `TAB` leaves what is typed and goes on to the next stop, until the
//!   person moves in the list (ADR 0379).
//! - An item that takes in the value it stands on goes in whole, at the primary cursor only
//!   ([`super::value`]).
//! - Its lines after the first go in with the indentation of where it goes ([`super::lines`]).
//! - Its last `;` stays out where one is right after it already, at each cursor by itself. Not of the
//!   person's own.
//! - The closer after its last stop is one that typing it steps over (ADR 0218).

use std::collections::BTreeMap;
use std::ops::Range;

use super::super::super::Editor;
use super::super::snippet::{Copy, fills_at};
use super::extra::covered_after;
use super::lines::{INDENTED_BYTES_MAX, Places, indented};
use super::text::{text_is, text_of, with_lead};
use super::value::Own;
use super::{CompletionPopup, CompletionPopupKind, others_with_word};
use crate::buffer::{Buffer, BufferId, ContentId, EditError, Replacement};
use crate::rope::Rope;
use crate::selection::{OffsetEdit, SelectionSet, follow_ranges};

/// What an item inserts, its stops if it is a snippet, and the range it replaces as places in the
/// offsets the popup follows.
pub(super) struct Insert {
    pub(super) text: Box<str>,
    pub(super) stops: Box<[Vec<Range<usize>>]>,
    /// What those of its stops that are a choice offer.
    pub(super) choices: Box<[(usize, Vec<String>)]>,
    pub(super) kind: CompletionPopupKind,
    /// Its lines go in as they are.
    pub(super) as_is: bool,
    /// It is a snippet of the person's own (ADR 0383).
    pub(super) own: bool,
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

/// The stops of a snippet at each place it went in, and what those that are a choice offer.
type Filled<'a> = (&'a [&'a [Vec<Range<usize>>]], &'a [(usize, Vec<String>)]);

impl Insert {
    /// Whether it is a snippet with a stop to fill in, or an end before its text's.
    pub(super) fn fills(&self) -> bool {
        let end = self.text.len();
        match &*self.stops {
            [] => false,
            [last] => last.first().is_some_and(|last| *last != (end..end)),
            _ => true,
        }
    }

    /// A snippet's name: its text before the opener of its first stop, else before its first
    /// opener, quote or stop. All of it for any other item, or with nothing before those.
    pub(super) fn name(&self) -> &str {
        if self.stops.is_empty() {
            return &self.text;
        }
        let text = &*self.text;
        let opens = |at: usize| matches!(text.as_bytes().get(at), Some(b'(' | b'<' | b'{' | b'['));
        let first = (self.stops.iter().flatten())
            .map(|place| place.start)
            .min()
            .unwrap_or(text.len());
        let opener = first.checked_sub(1).filter(|&at| opens(at));
        let end = opener
            // `operator()()`.
            .or_else(|| text.strip_suffix("()").map(str::len))
            .or_else(|| text.find(['(', '<', '{', '[', '"']))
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
        next == Some('(') || (matches!(next, Some('<' | '{')) && opener == next)
    }

    /// Whether its last character is a `;` that `next`, the text after it, starts with already. Not
    /// of a `;;`, which is a sign of its own, nor of the person's own (ADR 0383).
    pub(super) fn ended_by(&self, next: Option<char>) -> bool {
        let before = self.text.strip_suffix(';').unwrap_or_default();
        next == Some(';') && !self.own && !before.is_empty() && !before.ends_with(';')
    }
}

/// `text` without its last character, a `;`, and its stops, none past its end.
fn unended((mut text, mut stops): (String, Places)) -> (String, Places) {
    text.pop();
    for place in stops.iter_mut().flatten() {
        place.end = place.end.min(text.len());
        place.start = place.start.min(place.end);
    }
    (text, stops)
}

/// The character at `offset`.
pub(super) fn char_at(text: &Rope, offset: usize) -> Option<char> {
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

    /// As [`Editor::completion_popup_insert`], but while a snippet is being filled in and the person has
    /// not moved in the list, the popup closes, what is typed stays, and the cursor goes on to the
    /// next stop (ADR 0379). The edits besides its own of an item typed whole, such as a `use` line,
    /// are still made.
    ///
    /// # Errors
    ///
    /// Those of [`Editor::completion_popup_insert`].
    pub fn completion_popup_insert_or_next(&mut self) -> Result<(), Option<EditError>> {
        self.follow_completion_popup();
        let choice = (self.completion_popup()).is_some_and(|popup| popup.choice);
        if !self.completion_popup_tab_goes_on() {
            self.completion_popup_insert()?;
            if choice {
                self.snippet_next();
            }
            return Ok(());
        }
        if choice {
            // What is typed or there stays, as another value would be a surprise.
            self.close_completion_popup();
            self.snippet_next();
            return Ok(());
        }
        let typed = (self.servers.popup.as_ref()).and_then(|popup| self.typed_already(popup));
        match typed {
            Some((_, _, true)) => self.completion_popup_insert()?,
            Some((item, ranges, false)) => {
                let Some(popup) = self.servers.popup.take() else {
                    return Err(None);
                };
                let (window, buffer) = self.current();
                let (began, before) = (Some(buffer.undo_mark()), window.selections.clone());
                // They may still come.
                self.note_inserted(&popup, item, (began, before), ranges);
                self.free_on_the_worker(Box::new(popup));
            }
            None => self.close_completion_popup(),
        }
        self.snippet_next();
        Ok(())
    }

    /// Whether `TAB` leaves what is typed and goes on to the next stop: with the popup open over a
    /// stop, until the person moves in the list.
    pub fn completion_popup_tab_goes_on(&self) -> bool {
        let revision = self.current().1.revision();
        self.snippet_filling()
            && (self.completion_popup()).is_some_and(|popup| popup.moved != Some(revision))
    }

    /// The selected item of `popup` and what it would replace, if all it would put in there is typed
    /// already, at every cursor, and whether edits besides its own are known.
    fn typed_already(&self, popup: &CompletionPopup) -> Option<(usize, Vec<Range<usize>>, bool)> {
        let item = popup.matched.selected_item()?;
        let insert = popup.inserts.get(item)?;
        let (window, buffer) = self.current();
        let extra = (popup.extras.get(item).and_then(Option::as_ref))
            .is_some_and(|(_, extra)| !extra.is_empty());
        let own = self.replaced(popup, item)?;
        let (new, fills) = self.going_in(insert, Part::Whole, &own);
        let ranges = own.ranges;
        let same = own.value.is_none()
            && ranges.len() == window.selections.len()
            && !fills
            && (ranges.iter()).all(|range| text_is(buffer.text(), range.clone(), new));
        same.then_some((item, ranges, extra))
    }

    /// What `popup`'s item `item` replaces: at the primary cursor first, and the word at each other
    /// cursor that has the same one before it, with what it replaces before the word if that is there
    /// too, but at none for an item that takes in a value.
    pub(super) fn replaced(&self, popup: &CompletionPopup, item: usize) -> Option<Own> {
        let insert = popup.inserts.get(item)?;
        if popup.choice {
            return self.at_the_choice();
        }
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let at = |place: usize| popup.followed.get(place).copied();
        let (ident, start) = (at(popup.ident)?, at(popup.start)?);
        let range = (insert.range)
            .and_then(|(from, to)| Some((at(from)?, at(to)?)))
            .map_or(start..cursor, |(from, to)| from..to.max(cursor));
        let word = text_of(buffer.text(), ident..cursor);
        let value = self.value_start(popup, item, &range);
        // What it replaces before the word, such as the `<` of an element.
        let lead = text_of(buffer.text(), range.start.min(ident)..ident);
        let others = others_with_word(buffer.text(), &window.selections, &word)
            .map(|word| with_lead(buffer.text(), &window.selections, &lead, word))
            .take_while(|_| value.is_none());
        let ranges = std::iter::once(range).chain(others).collect();
        Some(Own { ranges, value })
    }

    /// Inserts `part` of the popup's selected item, and closes it.
    pub(super) fn insert_part(&mut self, part: Part) -> Result<(), Option<EditError>> {
        self.follow_completion_popup();
        let popup = self.servers.popup.take().ok_or(None)?;
        let result = self.insert_selected(&popup, part);
        self.free_on_the_worker(Box::new(popup));
        result
    }

    /// The text of `insert` that goes in over each range of `own`, and whether it is a snippet to fill in
    /// there. It is the same at all of them, so that they stay alike as they are typed in.
    pub(super) fn going_in<'a>(
        &self,
        insert: &'a Insert,
        part: Part,
        own: &Own,
    ) -> (&'a str, bool) {
        let ranges = &own.ranges[..];
        if insert.stops.is_empty() {
            return (&insert.text, false);
        }
        let text = self.current().1.text();
        let function = insert.kind == CompletionPopupKind::Function;
        let too_many = || {
            !fills_at(&insert.stops, ranges.len())
                || ranges.iter().any(|range| self.nests_too_deep(range))
        };
        // Of the person's own no name is part of the text (ADR 0383).
        if own.value.is_some() || insert.own {
            return (&insert.text, insert.fills() && !too_many());
        }
        let alone = (part == Part::Name && insert.has_name())
            || (insert.fills() && too_many())
            || (ranges.iter()).any(|range| {
                insert.opened_by(char_at(text, range.end))
                    || (function && self.takes_address(range.start))
            });
        if alone {
            (insert.name(), false)
        } else if part == Part::Shown {
            (insert.shown(), false)
        } else {
            (&insert.text, insert.fills())
        }
    }

    /// The text of `insert` as it goes in at each range of `own`, with its stops: an index into the
    /// texts for each, or none where it goes in as it is. Its lines are indented as where it goes, if
    /// it has more than one and all are within a bound, and its last `;` stays out before another.
    fn texts_at(&self, insert: &Insert, own: &Own) -> (Vec<(String, Places)>, Vec<Option<usize>>) {
        let ranges = &own.ranges[..];
        let bytes = insert.text.len().saturating_mul(ranges.len());
        let lines = !insert.as_is && insert.text.contains('\n') && bytes <= INDENTED_BYTES_MAX;
        let text = self.current().1.text();
        let mut texts = Vec::new();
        // Many cursors are often at one column.
        let mut known: BTreeMap<(usize, bool), Option<usize>> = BTreeMap::new();
        let at = (ranges.iter()).map(|range| {
            let indentation = lines.then(|| self.indentation_at(own.value.unwrap_or(range.start)));
            let column = indentation.as_ref().map_or(0, |(column, ..)| *column);
            let ended = insert.ended_by(char_at(text, range.end));
            *known.entry((column, ended)).or_insert_with(|| {
                let lined = indentation
                    .and_then(|indentation| indented(&insert.text, &insert.stops, indentation));
                let made = if ended {
                    let whole = || (insert.text.to_string(), insert.stops.to_vec());
                    unended(lined.unwrap_or_else(whole))
                } else {
                    lined?
                };
                texts.push(made);
                Some(texts.len() - 1)
            })
        });
        let at = at.collect();
        (texts, at)
    }

    fn insert_selected(
        &mut self,
        popup: &CompletionPopup,
        part: Part,
    ) -> Result<(), Option<EditError>> {
        let item = popup.matched.selected_item().ok_or(None)?;
        let insert = popup.inserts.get(item).ok_or(None)?;
        let own = self.replaced(popup, item).ok_or(None)?;
        let (new, fills) = self.going_in(insert, part, &own);
        let (texts, at) = if new.len() == insert.text.len() {
            self.texts_at(insert, &own)
        } else {
            (Vec::new(), vec![None; own.ranges.len()])
        };
        let ranges = own.ranges;
        let gone_in = |at: &Option<usize>| match at.and_then(|at| texts.get(at)) {
            Some((text, stops)) => (text.as_str(), &stops[..]),
            None => (new, &insert.stops[..]),
        };
        let mut edits: Vec<Replacement<'_>> = (ranges.iter().zip(&at))
            .map(|(range, at)| Replacement {
                range: range.clone(),
                text: gone_in(at).0,
            })
            .collect();
        let stops: Vec<_> = at.iter().map(|at| gone_in(at).1).collect();
        let id = self.window().buffer();
        let extra = popup.extras.get(item).and_then(Option::as_ref);
        let Some(extra) = self.extras_now(extra, &ranges) else {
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
        // What is there already, with its cursor after it, leaves no step to undo.
        let (window, buffer) = self.current();
        let there = ranges[0].end == window.selections.primary().cursor
            && (edits.iter()).all(|edit| text_is(buffer.text(), edit.range.clone(), edit.text));
        let changing = if there { &[] } else { &edits[..] };
        let applied = self.apply_edits(id, changing).map_err(Some);
        if applied.is_ok() {
            self.went_in(
                (popup, item),
                (began, before),
                (&edits, ranges.len()),
                fills.then_some((&stops[..], &insert.choices[..])),
            );
        }
        if apart {
            self.end_undo_group();
        }
        applied
    }

    /// After `edits`, the first `own` of them its own, put in `popup`'s item `item`: what it leaves to
    /// do, with the snippet started whose stops in each of its own are `filled`.
    fn went_in(
        &mut self,
        (popup, item): (&CompletionPopup, usize),
        from: (Option<(ContentId, u64)>, SelectionSet),
        (edits, own): (&[Replacement<'_>], usize),
        filled: Option<Filled<'_>>,
    ) {
        let id = self.window().buffer();
        // A choice's value is the snippet's own, and no completion chosen.
        if !popup.choice {
            self.record_chosen(id, popup, item);
        }
        self.say_extra_changed(id, edits, own);
        let mut covered = covered_after(edits);
        if let Some((stops, choices)) = filled {
            let copies: Vec<Copy<'_>> = (covered.iter().cloned())
                .zip(stops.iter().copied())
                .collect();
            // The first stop's lines may get their indentation.
            let blanks = self.fill_in((&copies, choices), edits);
            covered.sort_by_key(|range| (range.start, range.end));
            follow_ranges(&mut covered, &blanks);
        }
        self.note_inserted(popup, item, from, covered);
    }

    /// Starts filling in the snippet that went in as `copies` by the first of `edits`. The closer right
    /// after the last place of its stops but the end becomes one to step over. Returns the indentation
    /// it put in at blank lines.
    fn fill_in(
        &mut self,
        (copies, choices): (&[Copy<'_>], &[(usize, Vec<String>)]),
        edits: &[Replacement<'_>],
    ) -> Vec<OffsetEdit> {
        let closer = |((whole, stops), edit): (&Copy<'_>, &Replacement<'_>)| {
            let closes =
                |&end: &usize| matches!(edit.text.as_bytes().get(end), Some(b')' | b']' | b'}'));
            let ends = stops.iter().flatten().map(|place| place.end);
            ends.filter(closes).max().map(|end| whole.start + end)
        };
        let mut closers: Vec<usize> = copies.iter().zip(edits).filter_map(closer).collect();
        closers.sort_unstable();
        // First, as they follow the indentation.
        self.brought_closers.add(self.window().buffer(), &closers);
        self.start_snippet_with(copies, choices)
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
mod ended_tests;
#[cfg(test)]
mod own_tests;
#[cfg(test)]
mod several_tests;
#[cfg(test)]
mod tab_tests;
#[cfg(test)]
pub(super) mod tests;
