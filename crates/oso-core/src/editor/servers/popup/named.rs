//! When an item goes in by its name alone (ADR 0379): by the person's key for it, and a function's
//! after a C or C++ `&` that takes its address.
//!
//! Must not depend on: `command` or `keymap`, or the host's servers, threads or I/O.

use crate::buffer::{EditError, Mode};
use crate::rope::Rope;
use crate::sum_tree::Bias;

use super::super::super::Editor;
use super::insert::{Insert, Part};
use super::text::text_of;

/// The most bytes read before the word for what is there.
const BEFORE_BYTES_MAX: usize = 256;

impl Editor {
    /// Inserts the name alone of the popup's selected item and closes it (ADR 0379): a call without
    /// its arguments. An item with no such name, a template too, goes in as
    /// [`Editor::completion_popup_insert`] puts it in.
    ///
    /// # Errors
    ///
    /// Those of [`Editor::completion_popup_insert`].
    pub fn completion_popup_insert_name(&mut self) -> Result<(), Option<EditError>> {
        self.insert_part(Part::Name)
    }

    /// Whether [`Editor::completion_popup_insert_name`] would put in something else than
    /// [`Editor::completion_popup_insert`] does.
    pub fn completion_popup_names(&self) -> bool {
        let Some(popup) = self.completion_popup() else {
            return false;
        };
        let insert = (popup.matched.selected_item()).and_then(|item| popup.inserts.get(item));
        insert
            .filter(|insert| insert.has_name())
            .is_some_and(|insert| {
                self.replaced(popup, insert).is_some_and(|(_, range)| {
                    let whole = self.going_in(insert, Part::Whole, &range).0;
                    whole != self.going_in(insert, Part::Name, &range).0
                })
            })
    }

    /// Whether a function named at `start` in the selected window's buffer has its address taken: in
    /// C or C++, after a `&` with no value before it.
    pub(super) fn takes_address(&self, start: usize) -> bool {
        let buffer = self.current().1;
        matches!(buffer.mode(), Mode::C | Mode::Cpp) && after_ampersand(buffer.text(), start)
    }
}

impl Insert {
    /// Whether it has a name that can go in alone, and more after it.
    pub(super) fn has_name(&self) -> bool {
        self.kind != super::CompletionPopupKind::Template && self.has_more()
    }
}

/// Whether what is before `start`, the qualifiers of a name left out (`&ns::name`), is a `&` that is
/// no operator between two values: after the start of the text, an opener, an operator, `,`, `;`,
/// `=` or `return`.
fn after_ampersand(text: &Rope, start: usize) -> bool {
    let from = text.clip_offset(start.saturating_sub(BEFORE_BYTES_MAX), Bias::Right);
    let before = text_of(text, from..start);
    let mut before = before.trim_end();
    while let Some(scope) = before.strip_suffix("::") {
        before = scope.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    }
    let Some(value) = before.trim_end().strip_suffix('&') else {
        return false;
    };
    if value.ends_with('&') {
        return false;
    }
    let value = value.trim_end();
    let Some(last) = value.chars().next_back() else {
        // The start of the text, or too many blanks to tell.
        return from == 0;
    };
    let word = value.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_');
    &value[word.len()..] == "return" || "([{,;=+-*/%<>!&|^~?:".contains(last)
}

#[cfg(test)]
mod tests;
