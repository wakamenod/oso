//! What an answer `C-M-i` asked for does before its popup shows (ADR 0238, (c)), as Emacs's
//! `completion-at-point` does with Corfu and Emacs's own completion styles: one match goes in
//! whole, as `TAB` would put it, and the matches' common prefix longer than the word goes in
//! first, the popup then open over them.
//!
//! Must not depend on: `command`, `keymap` or the host; the host says that `C-M-i` asked.
//!
//! - The prefix is the one the matches' insert texts share, of a snippet its name alone (ADR
//!   0379), and only when it starts with the word, case-sensitively, every match's text starts
//!   with it too, so that each still matches, and every match replaces the word and no more, as
//!   the prefix does. It ends where a word does, as the popup follows one.
//! - It goes in as one edit, at the primary cursor and at each other whose word before it is
//!   the same, as an item does (ADR 0138, Q21).
//! - A match inserted whole has its resolve asked for after the insert, so that its edits
//!   besides its own join the insert's undo step, as for any item inserted before its resolve
//!   came (step 9b).

use crate::buffer::{EditError, Replacement};

use super::super::super::Editor;
use super::insert::Part;
use super::{others_with_word, text_of};

impl Editor {
    /// After an answer `C-M-i` asked for opened the popup: a sole match goes in, or the
    /// matches' common prefix does and the popup narrows to it.
    pub(super) fn complete_invoked(&mut self) {
        let Some(popup) = self.servers.popup.as_mut() else {
            return;
        };
        if popup.matched.len() == 1 {
            self.insert_resolving_after(Part::Whole);
            return;
        }
        let Some(prefix) = self.common_prefix() else {
            return;
        };
        let (window, buffer) = self.current();
        let Some(popup) = self.servers.popup.as_ref() else {
            return;
        };
        let text = buffer.text();
        let cursor = window.selections.primary().cursor;
        let Some(&ident) = popup.followed.get(popup.ident) else {
            return;
        };
        let word = text_of(text, ident..cursor);
        let ranges = std::iter::once(ident..cursor)
            .chain(others_with_word(text, &window.selections, &word))
            .collect::<Vec<_>>();
        let edits: Vec<Replacement<'_>> = (ranges.into_iter())
            .map(|range| Replacement {
                range,
                text: &prefix,
            })
            .collect();
        let id = window.buffer();
        match self.apply_edits(id, &edits) {
            Ok(()) => self.follow_completion_popup(),
            Err(error) => self.error(error.to_string()),
        }
    }

    /// Inserts `part` of the selected item, its resolve, if it needs one and was not asked
    /// for yet, asked for once it went in; an error goes to the echo area.
    pub(super) fn insert_resolving_after(&mut self, part: Part) {
        if let Err(Some(error)) = self.insert_then_resolve(part) {
            self.error(error.to_string());
        }
    }

    /// Inserts `part` of the selected item as [`Editor::insert_resolving_after`] does, and says how it
    /// went, as [`Editor::completion_popup_insert`] does.
    pub(super) fn insert_then_resolve(&mut self, part: Part) -> Result<(), Option<EditError>> {
        let popup = self.servers.popup.as_mut().ok_or(None)?;
        let item = popup.matched.selected_item().ok_or(None)?;
        let asked = popup.resolving == Some(item);
        if !asked && popup.extras.get(item).is_none_or(Option::is_none) {
            popup.resolving = Some(item);
            self.servers.resolve_inserted = Some((popup.serial, item));
        }
        let inserted = self.insert_part(part);
        if inserted.is_err() {
            self.servers.resolve_inserted = None;
        }
        inserted
    }

    /// The prefix the popup's matches all insert, when it is longer than the word and starts
    /// with it, each match's text starts with it, and each replaces the word and no more.
    fn common_prefix(&self) -> Option<String> {
        let popup = self.servers.popup.as_ref()?;
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let at = |place: usize| popup.followed.get(place).copied();
        let ident = at(popup.ident)?;
        let mut prefix: Option<&str> = None;
        for place in 0..popup.matched.len() {
            let item = popup.matched.item_at(place)?;
            let insert = popup.inserts.get(item)?;
            let (from, to) = match insert.range {
                Some((from, to)) => (at(from)?, at(to)?.max(cursor)),
                None => (at(popup.start)?, cursor),
            };
            if (from, to) != (ident, cursor) {
                return None;
            }
            // The word of the person's own is no part of its text (ADR 0383).
            let word = popup.shown.get(item).map(|row| row.text());
            let name = word.filter(|_| insert.own).unwrap_or(insert.name());
            prefix = Some(prefix.map_or(name, |prefix| shared(prefix, name)));
        }
        let prefix = prefix?;
        // Past the word's end the popup would close over it.
        let end = prefix.find(|c: char| !c.is_alphanumeric() && c != '_');
        let prefix = &prefix[..end.unwrap_or(prefix.len())];
        let word = text_of(buffer.text(), ident..cursor);
        let starts = |place: usize| {
            (popup.matched.get(place)).is_some_and(|row| row.text().starts_with(prefix))
        };
        let longer = prefix.len() > word.len() && prefix.starts_with(word.as_str());
        let kept = longer && (0..popup.matched.len()).all(starts);
        kept.then(|| prefix.to_owned())
    }
}

/// The longest start `a` and `b` share, in whole characters.
fn shared<'a>(a: &'a str, b: &str) -> &'a str {
    let mut end = 0;
    for ((at, x), y) in a.char_indices().zip(b.chars()) {
        if x != y {
            break;
        }
        end = at + x.len_utf8();
    }
    &a[..end]
}

#[cfg(test)]
mod tests;
