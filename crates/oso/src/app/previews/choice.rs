//! Which of a file's previews is chosen, as the code changes (ADR 0360, step 3).
//!
//! Must not depend on: the editor, or how the list is written.
//!
//! - While a bracket is open the grammar may lose a preview for a moment. The chosen one is then
//!   kept in mind, and no other takes its place until the file is saved without it.

use oso_core::editor::NamedPreview;

/// The preview at `at` in `rows`, by its name and how many of that name come before it.
pub(super) fn key_of(rows: &[NamedPreview], at: usize) -> (String, usize) {
    let name = &rows[at].name;
    let before = (rows[..at].iter()).filter(|row| row.name == *name).count();
    (name.clone(), before)
}

/// The chosen preview: its place among the rows, or what is known of it while it is missing.
#[derive(Default)]
pub(super) struct Choice {
    kept: Option<Kept>,
    at: Option<usize>,
}

struct Kept {
    name: String,
    /// How many of its name come before it.
    nth: usize,
    /// Its row when it was seen last.
    row: usize,
}

impl Choice {
    /// Its row; `None` with no preview, and while it is missing.
    pub(super) fn at(&self) -> Option<usize> {
        self.at
    }

    /// The chosen preview, by its name and how many of that name come before it, also while it is
    /// missing.
    pub(super) fn key(&self) -> Option<(String, usize)> {
        (self.kept.as_ref()).map(|kept| (kept.name.clone(), kept.nth))
    }

    /// Chooses the row `at` of `rows`, if there is one.
    pub(super) fn take(&mut self, rows: &[NamedPreview], at: usize) {
        if at >= rows.len() {
            return;
        }
        self.at = Some(at);
        let (name, nth) = key_of(rows, at);
        self.kept = Some(Kept { name, nth, row: at });
    }

    /// Chooses the one that holds the cursor, if any does: of several that share an annotation, the
    /// chosen one stays, and else the first is chosen. Else, where `inside` is in a definition:
    /// of the previews it has, the chosen one stays, and else the first is chosen.
    pub(super) fn enter(&mut self, rows: &[NamedPreview], cursor: usize, inside: usize) {
        let own = |row: &NamedPreview| (row.start..row.end).contains(&cursor);
        if let Some(row) = rows.iter().rfind(|row| own(row)) {
            let its = |other: &NamedPreview| (other.start, other.end) == (row.start, row.end);
            return self.stay_or_first(rows, its);
        }
        let Some(held) = rows.iter().rfind(|row| row.definition.contains(&inside)) else {
            return;
        };
        self.stay_or_first(rows, |row| row.definition == held.definition);
    }

    /// The chosen one stays if it is one of `its`; else the first of them is chosen.
    fn stay_or_first(&mut self, rows: &[NamedPreview], its: impl Fn(&NamedPreview) -> bool) {
        if !self.at.and_then(|at| rows.get(at)).is_some_and(&its)
            && let Some(at) = rows.iter().position(its)
        {
            self.take(rows, at);
        }
    }

    /// Chooses the next or the previous one; the ends stay.
    pub(super) fn step(&mut self, rows: &[NamedPreview], forward: bool) {
        let from = self.at.or(self.kept.as_ref().map(|kept| kept.row));
        let to = match (from, forward) {
            (Some(at), true) => at + 1,
            (Some(at), false) => at.saturating_sub(1),
            (None, _) => 0,
        };
        self.take(rows, to.min(rows.len().saturating_sub(1)));
    }

    /// Finds the chosen one in `now`, which was `before`: by its name, else by its row when
    /// there are as many as before, as when it was renamed. One that is missing is kept in mind
    /// until the file is `saved`, and then the row it was on, or the last, is chosen.
    pub(super) fn follow(&mut self, before: &[NamedPreview], now: &[NamedPreview], saved: bool) {
        let Some(kept) = &self.kept else {
            return self.take(now, 0);
        };
        let row = kept.row;
        let named = (now.iter().enumerate())
            .filter(|(_, r)| r.name == kept.name)
            .nth(kept.nth)
            .map(|(at, _)| at);
        let same_count = (self.at.is_some() && before.len() == now.len()).then_some(row);
        let found = named.or(same_count);
        match found.or_else(|| saved.then(|| row.min(now.len().saturating_sub(1)))) {
            Some(at) if at < now.len() => self.take(now, at),
            _ => self.at = None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Choice, NamedPreview};

    fn rows(names: &[&str]) -> Vec<NamedPreview> {
        (names.iter().enumerate())
            .map(|(at, name)| NamedPreview {
                name: (*name).to_owned(),
                line: at * 4 + 1,
                start: at * 40,
                end: at * 40 + 30,
                definition: at * 40..at * 40 + 30,
                function: (*name).to_owned(),
                nth: 0,
                own: None,
                library: false,
            })
            .collect()
    }

    #[test]
    fn the_cursors_preview_is_chosen_and_stays_when_it_leaves() {
        let all = rows(&["a", "b", "c"]);
        let mut choice = Choice::default();
        choice.follow(&[], &all, true);
        assert_eq!(choice.at(), Some(0), "the first at the start");
        choice.enter(&all, 45, 45);
        assert_eq!(choice.at(), Some(1));
        choice.enter(&all, 75, 75);
        assert_eq!(choice.at(), Some(1), "between two");
        choice.step(&all, true);
        choice.step(&all, true);
        assert_eq!(choice.at(), Some(2), "the end stays");
        choice.step(&all, false);
        assert_eq!(choice.at(), Some(1));
    }

    /// Two rows can share a definition, as two `@Preview` of one function do.
    #[test]
    fn of_a_functions_previews_the_cursors_is_chosen_or_the_chosen_stays() {
        let mut all = rows(&["short", "light", "dark"]);
        for row in &mut all[1..] {
            row.definition = 120..200;
        }
        let mut choice = Choice::default();
        choice.take(&all, 0);
        choice.enter(&all, 150, 150);
        assert_eq!(choice.at(), Some(1), "the function's first");
        choice.enter(&all, 85, 85);
        assert_eq!(choice.at(), Some(2), "its own `@Preview`");
        choice.enter(&all, 150, 150);
        assert_eq!(choice.at(), Some(2), "it stays in the function");
        choice.enter(&all, 115, 120);
        assert_eq!(choice.at(), Some(2), "and on another annotation of it");
        choice.enter(&all, 5, 5);
        assert_eq!(choice.at(), Some(0));
    }

    /// The rows of `@PreviewLightDark` share an annotation too.
    #[test]
    fn of_an_annotations_previews_the_first_is_chosen_or_the_chosen_stays() {
        let mut all = rows(&["other", "light", "dark"]);
        for row in &mut all[1..] {
            (row.start, row.end, row.definition) = (40, 70, 80..200);
        }
        let mut choice = Choice::default();
        choice.take(&all, 0);
        choice.enter(&all, 50, 80);
        assert_eq!(choice.at(), Some(1), "its first");
        choice.step(&all, true);
        choice.enter(&all, 51, 80);
        assert_eq!(choice.at(), Some(2), "the chosen one stays");
    }

    #[test]
    fn a_chosen_preview_that_is_missing_for_a_moment_is_not_replaced() {
        let all = rows(&["a", "b", "c"]);
        let mut choice = Choice::default();
        choice.take(&all, 1);
        // A bracket is open: it and what is below it are lost.
        let fewer = rows(&["a"]);
        choice.follow(&all, &fewer, false);
        assert_eq!(choice.at(), None);
        // Still open at the next key.
        choice.follow(&fewer, &fewer, false);
        assert_eq!(choice.at(), None);
        choice.follow(&fewer, &all, false);
        assert_eq!(choice.at(), Some(1), "it is back");
    }

    #[test]
    fn one_that_is_gone_when_the_file_is_saved_gives_way_to_its_row() {
        let all = rows(&["a", "b", "c"]);
        let mut choice = Choice::default();
        choice.take(&all, 2);
        let fewer = rows(&["a", "b"]);
        choice.follow(&all, &fewer, false);
        assert_eq!(choice.at(), None);
        choice.follow(&fewer, &fewer, true);
        assert_eq!(choice.at(), Some(1));
        choice.follow(&fewer, &[], true);
        assert_eq!(choice.at(), None);
    }

    #[test]
    fn a_rename_an_insertion_and_twins_keep_the_choice() {
        let mut choice = Choice::default();
        let before = rows(&["a", "", ""]);
        choice.take(&before, 2);
        choice.follow(&before, &rows(&["new", "a", "", ""]), false);
        assert_eq!(choice.at(), Some(3), "the second with no name");
        let now = rows(&["new", "a", "", "named"]);
        choice.follow(&rows(&["new", "a", "", ""]), &now, false);
        assert_eq!(choice.at(), Some(3), "renamed");
    }
}
