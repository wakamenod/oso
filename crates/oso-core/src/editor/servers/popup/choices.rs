//! The list of the values a snippet's stop offers (ADR 0379, step 6): opened when the cursors come to a
//! stop that is a choice, with the value that is there selected, in the completion popup.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O; no server is asked.
//!
//! - It stays while the cursor is in that stop and a value matches what is typed there. It is matched
//!   against all of the stop's text up to the cursor, as a value is not always a word.
//! - A value goes in over the whole stop, at each of its places and in each copy of the snippet.
//! - `TAB` keeps what is there and goes on, but once the person moved in the list it takes that value and
//!   goes on at once. `RET` takes the value and stays.

use std::ops::Range;

use super::super::super::Editor;
use super::insert::Insert;
use super::text::text_of;
use super::value::Own;
use super::{
    COMPLETION_POPUP_ROWS, CompletionPopup, CompletionPopupKind, WORD_BYTES_MAX, shown_text,
};
use crate::complete::{Candidate, Candidates};

impl Editor {
    /// Opens the list of what the stop the cursors are at offers, if it is a choice, with the value that is
    /// there selected. Whether it did.
    pub fn offer_choices(&mut self) -> bool {
        self.close_completion_popup();
        self.servers.popup = self.choices_popup();
        self.follow_choices();
        let there = (self.at_the_choice())
            .map(|own| text_of(self.current().1.text(), own.ranges[0].clone()));
        let Some(popup) = &mut self.servers.popup else {
            return false;
        };
        let is_there = |&place: &usize| {
            let item = popup.matched.item_at(place);
            let insert = item.and_then(|item| popup.inserts.get(item));
            insert.is_some_and(|insert| there.as_deref() == Some(&*insert.text))
        };
        if let Some(place) = (0..popup.matched.len()).find(is_there) {
            popup.matched.select(place);
            popup.matched.keep_in_view(COMPLETION_POPUP_ROWS);
        }
        true
    }

    /// The list of all that the stop the cursors are at offers.
    fn choices_popup(&self) -> Option<CompletionPopup> {
        let start = self.at_the_choice()?.ranges.first()?.start;
        let (window, buffer) = self.current();
        let filling = self.servers.filling.last()?;
        // A line break has no place in a row.
        let offered: Vec<&String> = (filling.offers(window.selections.primary().cursor).iter())
            .filter(|value| !value.contains(char::is_control))
            .collect();
        if buffer.is_secret() || offered.is_empty() {
            return None;
        }
        let matched: Vec<_> = (offered.iter())
            .map(|value| Candidate::new(value.as_str(), "", ""))
            .collect();
        let shown: Vec<_> = (offered.iter())
            .map(|value| Candidate::unmatched(shown_text(value), ""))
            .collect();
        let inserts = (offered.iter()).map(|value| Insert {
            text: value.as_str().into(),
            stops: Box::default(),
            choices: Box::default(),
            kind: CompletionPopupKind::Other,
            as_is: true,
            own: false,
            range: None,
        });
        Some(CompletionPopup {
            window: window.id(),
            buffer: window.buffer(),
            followed: vec![start],
            ident: 0,
            start: 0,
            inserts: inserts.collect(),
            // None has other edits, which is known: no server is asked.
            extras: vec![Some((buffer.revision(), Vec::new())); offered.len()],
            matched: Candidates::in_given_order(matched.into()),
            shown: shown.into(),
            serial: 0,
            incomplete: false,
            resolving: None,
            moved: None,
            choice: true,
        })
    }

    /// Where a value goes in: the places of the stop the cursors are at, if it is a choice, the primary
    /// cursor's first.
    pub(super) fn at_the_choice(&self) -> Option<Own> {
        let filling = self.servers.filling.last()?;
        let cursor = self.window().selections.primary().cursor;
        if !self.snippet_filling() || filling.offers(cursor).is_empty() {
            return None;
        }
        let mut ranges = filling.current();
        let holds = |range: &Range<usize>| range.start <= cursor && cursor <= range.end;
        let primary = ranges.iter().position(holds)?;
        ranges[..=primary].rotate_right(1);
        Some(Own {
            ranges,
            value: None,
        })
    }

    /// Matches the values against what is typed in the stop, all of them while its text is as the cursor
    /// came to it, and closes the list once the cursors left it or none matches.
    pub(super) fn follow_choices(&mut self) {
        let Some(typed) = self.typed_at_the_choice() else {
            self.close_completion_popup();
            return;
        };
        let Some(popup) = &mut self.servers.popup else {
            return;
        };
        popup.matched.set_input_with(&typed, None);
        popup.matched.prefix_first();
        if popup.matched.is_empty() {
            self.close_completion_popup();
        }
        self.fit_completion_preview();
    }

    /// What is typed in the stop that the open list is of.
    fn typed_at_the_choice(&self) -> Option<String> {
        let popup = self.servers.popup.as_ref()?;
        let stop = self.at_the_choice()?.ranges.first()?.clone();
        let (window, buffer) = self.current();
        let primary = window.selections.primary();
        let same = window.id() == popup.window
            && window.buffer() == popup.buffer
            && popup.followed.first() == Some(&stop.start)
            && primary.cursor - stop.start <= WORD_BYTES_MAX;
        let whole = self.is_untouched_stop(primary);
        same.then(|| match whole {
            true => String::new(),
            false => text_of(buffer.text(), stop.start..primary.cursor),
        })
    }
}

#[cfg(test)]
mod tests;
