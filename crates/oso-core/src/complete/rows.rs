//! The rows a completion's list shows (ADR 0313, Q6): its candidates, and above the first of
//! each group's that show together a row with the group's title, which is never selected. A
//! list with no groups shows its candidates alone, one a row, but that a selected one may show
//! whole, on more rows (ADR 0361).
//!
//! Must not depend on: `editor` or `minibuffer`; a candidate is strings alone.
//!
//! - A title shows above a candidate whose group differs from the one before it, and above the
//!   first one shown, so that the group of what shows is always said.
//! - A title shows only with room for its candidate after it: none is the last row.

use super::{Candidate, Candidates};

/// A row a completion's list shows.
#[derive(Debug, Clone, Copy)]
pub enum ShownRow<'a> {
    /// A group's title, above its candidates.
    Title(&'a str),
    /// The candidate that shows at its place, from 0.
    Candidate(usize, &'a Candidate),
    /// A further line of the selected candidate above it, from 1, where that shows whole (ADR 0361).
    More(usize, &'a Candidate),
}

impl Candidates {
    /// The `rows` rows shown, from the first: the candidates, each group's title above them.
    pub fn shown_rows(&self, rows: usize) -> Vec<ShownRow<'_>> {
        self.rows_from(self.top, rows)
    }

    /// The rows its candidates and their groups' titles take, up to `most`.
    pub(crate) fn rows_needed(&self, most: usize) -> usize {
        (self.rows_from(0, most).iter())
            .filter(|row| !matches!(row, ShownRow::More(..)))
            .count()
    }

    /// The row the selected candidate shows on, of the `rows` shown, if it shows.
    pub fn selected_row(&self, rows: usize) -> Option<usize> {
        let selected = self.selected()?;
        (self.shown_rows(rows).iter())
            .position(|row| matches!(row, ShownRow::Candidate(place, _) if *place == selected))
    }

    /// The lines that the selected candidate takes below its first, or `None` if it shows as the others do.
    pub fn unfolded(&self) -> Option<usize> {
        self.unfolded.filter(|_| self.selected().is_some())
    }

    /// Gives the selected candidate `more` lines below its first, or shows it as the others with `None`.
    pub(crate) fn unfold(&mut self, more: Option<usize>) {
        self.unfolded = more;
    }

    /// The first candidate to show of `rows` rows so that the selected one is in view, its
    /// group's title too, moving the rows shown no more than it must.
    pub(crate) fn keep_in_view(&mut self, rows: usize) -> usize {
        if rows == 0 {
            return self.top;
        }
        if self.selected < self.top {
            self.top = self.selected;
        } else if self.selected >= self.top + rows {
            self.top = self.selected + 1 - rows;
        }
        // Rows past the last match show the ones before them instead.
        self.top = self.top.min(self.matches.len().saturating_sub(rows));
        // Titles take rows of their own: the first shown moves on until the selected one fits.
        while self.top < self.selected && !self.fits(self.top, rows) {
            self.top += 1;
        }
        self.top
    }

    /// Whether the selected candidate shows in `rows` rows from the candidate at `top`.
    fn fits(&self, top: usize, rows: usize) -> bool {
        let more = self.unfolded.unwrap_or(0);
        (self.rows_from(top, rows).iter())
            .position(|row| matches!(row, ShownRow::Candidate(place, _) if *place == self.selected))
            .is_some_and(|row| row + more < rows)
    }

    /// The rows from the candidate at `top`, at most `rows` of them.
    fn rows_from(&self, top: usize, rows: usize) -> Vec<ShownRow<'_>> {
        let mut shown = Vec::with_capacity(rows);
        let mut before: Option<&str> = None;
        for place in top..self.len() {
            if shown.len() >= rows {
                break;
            }
            let Some(candidate) = self.get(place) else {
                break;
            };
            let group = candidate.group();
            if let Some(title) = group
                && (place == top || group != before)
                && shown.len() + 2 <= rows
            {
                shown.push(ShownRow::Title(title));
            }
            before = group;
            shown.push(ShownRow::Candidate(place, candidate));
            if self.selected() == Some(place) {
                let more = self.unfolded.unwrap_or(0).min(rows - shown.len());
                shown.extend((1..=more).map(|line| ShownRow::More(line, candidate)));
            }
        }
        shown
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{Candidate, Candidates};
    use super::ShownRow;

    fn list(rows: &[(&str, Option<&str>)]) -> Candidates {
        let items: Arc<[Candidate]> = (rows.iter())
            .map(|(text, group)| {
                let candidate = Candidate::new(*text, "", "");
                match group {
                    Some(title) => candidate.in_group(*title),
                    None => candidate,
                }
            })
            .collect();
        Candidates::in_given_order(items)
    }

    /// The rows as text: a title as `# Title`, a candidate as its text.
    fn texts(candidates: &Candidates, rows: usize) -> Vec<String> {
        (candidates.shown_rows(rows).iter())
            .map(|row| match row {
                ShownRow::Title(title) => format!("# {title}"),
                ShownRow::Candidate(_, candidate) => candidate.text().to_owned(),
                ShownRow::More(line, _) => format!("+ {line}"),
            })
            .collect()
    }

    #[test]
    fn each_group_s_title_shows_above_its_candidates_and_a_list_with_none_is_as_before() {
        let open = Some("Open pages");
        let history = Some("History");
        let grouped = list(&[("a", open), ("b", open), ("c", history)]);
        assert_eq!(
            texts(&grouped, 10),
            ["# Open pages", "a", "b", "# History", "c"]
        );
        // A title never shows as the last row.
        assert_eq!(texts(&grouped, 4), ["# Open pages", "a", "b", "c"]);
        let plain = list(&[("a", None), ("b", None)]);
        assert_eq!(texts(&plain, 10), ["a", "b"]);
    }

    #[test]
    fn the_selected_candidate_stays_in_view_with_its_group_s_title() {
        let open = Some("Open pages");
        let history = Some("History");
        let mut grouped = list(&[
            ("a", open),
            ("b", open),
            ("c", history),
            ("d", history),
            ("e", history),
        ]);
        grouped.select(3);
        let top = grouped.keep_in_view(4);
        let shown = texts(&grouped, 4);
        assert!(shown.contains(&"d".to_owned()), "{shown:?} from {top}");
        // The first row shown says its group.
        assert!(shown[0].starts_with("# "), "{shown:?}");
        assert_eq!(
            grouped.selected_row(4),
            shown.iter().position(|row| row == "d")
        );
        grouped.select(4);
        grouped.keep_in_view(4);
        assert_eq!(texts(&grouped, 4), ["# History", "c", "d", "e"]);
        grouped.select(0);
        grouped.keep_in_view(4);
        assert_eq!(texts(&grouped, 4)[..2], ["# Open pages", "a"]);
    }
}
