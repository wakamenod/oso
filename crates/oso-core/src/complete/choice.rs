//! What is selected in a prompt's list, kept over a newer list of the same prompt (ADR 0322, as
//! amended): the host gives newer rows while the person types and moves.
//!
//! Must not depend on: `editor`, `command` or `keymap`, as its parent.

use super::Candidates;

/// When what is typed is selected until a candidate is moved to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputFirst {
    Never,
    /// While something is typed.
    Typed,
    /// Also while nothing is, so that no candidate is chosen unasked.
    Always,
}

/// What was selected: a row by its text, or what is typed, and whether it was moved to.
#[derive(Debug)]
pub(crate) struct Choice {
    /// The row's text; `None` where what is typed was selected.
    row: Option<Box<str>>,
    moved_to: bool,
}

impl Candidates {
    /// Selects what is typed when `first` says so, until a candidate is moved to; for a prompt that
    /// takes any text.
    pub(crate) fn prefer_input(&mut self, first: InputFirst) {
        self.input_first = first;
        self.on_input = self.typed_first();
    }

    /// Whether what is typed comes first now, in a prompt that prefers it.
    pub(super) fn typed_first(&self) -> bool {
        self.takes_input
            && self
                .input
                .as_deref()
                .is_some_and(|input| match self.input_first {
                    InputFirst::Never => false,
                    InputFirst::Typed => !input.is_empty(),
                    InputFirst::Always => true,
                })
    }

    /// Whether what is typed names a directory, as nothing follows its last `/` (ADR 0141).
    pub(super) fn directory_typed(&self) -> bool {
        self.selects_directory
            && self.takes_input
            && self.last_segment
            && self.input.as_deref() == Some("")
    }

    /// Selects what the input alone does, as a row moved to is of another path's list.
    pub(crate) fn forget_row(&mut self) {
        self.chosen = false;
        self.selected = 0;
        self.top = 0;
        self.on_input = self.directory_typed() || self.typed_first();
    }

    /// What is selected, to select it again in a newer list ([`Self::keep`]): what was moved to,
    /// or the first row while nothing is typed. `None` where the input alone selects, as its
    /// best match in the newer list is then the one meant.
    pub(crate) fn choice(&self) -> Option<Choice> {
        if !self.chosen && self.input.as_deref() != Some("") {
            return None;
        }
        let row = match self.selected_candidate() {
            Some(candidate) => Some(candidate.text().into()),
            None if self.on_input => None,
            None => return None,
        };
        Some(Choice {
            row,
            moved_to: self.chosen,
        })
    }

    /// Selects what `choice` named in an older list, if it is here still and matches.
    pub(crate) fn keep(&mut self, choice: &Choice) {
        let Some(row) = &choice.row else {
            self.on_input = self.takes_input;
            self.chosen = choice.moved_to;
            return;
        };
        let is_row = |&at: &usize| self.get(at).is_some_and(|c| c.text() == &**row);
        if let Some(place) = (0..self.len()).find(is_row) {
            self.select(place);
            self.chosen = choice.moved_to;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{Candidate, Candidates};

    fn list(rows: &[&str], input: &str) -> Candidates {
        let items: Arc<[Candidate]> = (rows.iter())
            .map(|row| Candidate::new(*row, "", ""))
            .collect();
        let mut list = Candidates::in_given_order(items);
        list.take_input();
        list.set_input(input);
        list
    }

    /// What is selected in `newer` once it keeps what `older` had selected.
    fn kept(older: &Candidates, mut newer: Candidates) -> Option<String> {
        if let Some(choice) = older.choice() {
            newer.keep(&choice);
        }
        newer.selected_candidate().map(|row| row.text().to_owned())
    }

    #[test]
    fn the_first_row_stays_selected_while_nothing_is_typed() {
        let older = list(&["r #2", "r #1"], "");
        let newer = || list(&["r #3", "r #2", "r #1"], "");
        assert_eq!(kept(&older, newer()).as_deref(), Some("r #2"));
        // Gone, the newer list's first is.
        assert_eq!(kept(&older, list(&["r #1"], "")).as_deref(), Some("r #1"));
        assert_eq!(kept(&list(&[], ""), newer()).as_deref(), Some("r #3"));
    }

    #[test]
    fn with_something_typed_only_a_row_moved_to_stays() {
        let mut older = list(&["r #12", "r #123"], "#12");
        let newer = || list(&["r #124", "r #12", "r #123"], "#12");
        assert!(older.choice().is_none(), "the input alone selects");
        older.move_by(1);
        assert_eq!(kept(&older, newer()).as_deref(), Some("r #123"));
    }

    #[test]
    fn what_is_typed_stays_selected_once_moved_to() {
        let mut older = list(&["r #12"], "1");
        older.move_by(-1);
        assert!(older.on_input());
        let mut newer = list(&["r #13", "r #12"], "1");
        newer.keep(&older.choice().unwrap());
        assert!(newer.on_input() && newer.selected_candidate().is_none());
    }
}
