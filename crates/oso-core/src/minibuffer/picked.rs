//! Where the parts of a row that picks a file or a buffer go: its name, its fact in a column the
//! rows shown share, and its word after that, cut where the row is narrow so that what decides
//! something goes last (ADR 0330).
//!
//! Must not depend on: `editor`, `command` or `keymap`; it places text in cells.
//!
//! The fact and the name are cut in their middle, the fact first, each down to [`LEAST`] cells.
//! Then the fact goes on to a `…` alone, which stays so that a match under it can be told. The
//! name's state and its word stay, but for a word that gives way.

use super::CUT;
use super::cut::{cells_of, cut_halves, cut_middle, cut_to};
use crate::complete::picked::{Part, Parts, WORD_GAP};
use crate::complete::{Candidate, Candidates, Query};

/// The cells a name and a fact keep while the other can give some.
const LEAST: usize = 16;

/// The fewest cells between a name and its fact.
const GAP: usize = 2;

/// What a piece of a row is, for its face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The name, or the state after it.
    Name,
    /// The fact and the word after it.
    Fact,
    /// What matched, or a `…` with a match under it.
    Match,
}

/// A piece of a row's text, at `column` of its cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    /// Where it starts.
    pub column: usize,
    /// What it says.
    pub text: &'a str,
    /// What it is.
    pub tone: Tone,
}

/// The columns the rows shown of a list that picks a file or a buffer share.
#[derive(Clone, Copy, Debug)]
pub struct PickedRows {
    columns: usize,
    fact: usize,
}

impl PickedRows {
    /// The columns of the first `rows` rows shown of `candidates`, each of `columns` cells, or
    /// `None` if none of them picks a file or a buffer. The facts start after the longest name,
    /// at most halfway across.
    pub fn of(candidates: &Candidates, rows: usize, columns: usize) -> Option<Self> {
        let nothing = Query::default();
        let longest = (candidates.shown(rows))
            .filter_map(|(_, candidate)| Parts::of(candidate, &nothing))
            .map(|parts| cells_of(parts.name.text) + state_cells(&parts))
            .max()?;
        Some(Self {
            columns,
            fact: (longest + GAP).min(columns / 2),
        })
    }

    /// The pieces of `candidate`'s row, with what `query` matched, from the first column on, or
    /// `None` if its row is another kind.
    pub fn pieces<'a>(&self, candidate: &'a Candidate, query: &Query) -> Option<Vec<Piece<'a>>> {
        let mut parts = Parts::of(candidate, query)?;
        let cells = self.cells(&mut parts);
        let mut row = Row {
            columns: self.columns,
            used: 0,
            pieces: Vec::new(),
        };
        row.cut(
            &parts.name,
            cut_middle(parts.name.text, cells.name),
            Tone::Name,
        );
        if !parts.state.is_empty() {
            row.used += 1;
            row.push(parts.state, Tone::Name);
        }
        if parts.fact.text.is_empty() && parts.word.text.is_empty() {
            return Some(row.pieces);
        }
        row.used = cells.fact_at.max(row.used + GAP);
        row.cut(
            &parts.fact,
            cut_halves(parts.fact.text, cells.fact),
            Tone::Fact,
        );
        if !parts.fact.text.is_empty() && !parts.word.text.is_empty() {
            row.push(WORD_GAP, Tone::Fact);
        }
        let room = self.columns.saturating_sub(row.used);
        let (shown, cut) = cut_to(parts.word.text, room);
        let cut = (!cut.is_empty()).then_some((shown, ""));
        row.cut(&parts.word, cut, Tone::Fact);
        Some(row.pieces)
    }

    /// The cells the name and the fact of `parts` have, and where the fact starts. A word that
    /// gives way is taken out where the fact would be cut for it.
    fn cells(&self, parts: &mut Parts<'_>) -> Cells {
        let (name, fact) = (cells_of(parts.name.text), cells_of(parts.fact.text));
        let state = state_cells(parts);
        let at = self.fact.max(name + state + GAP);
        if parts.gives_way && at + fact + word_cells(parts) > self.columns {
            parts.word = Part::default();
        }
        // A word is cut only where not even a `…` each for the name and the fact would be left.
        let word = word_cells(parts).min(self.columns.saturating_sub(state + GAP + 2));
        // What is left to the fact in its column, and to both.
        let beside = self.columns.saturating_sub(at + word);
        let both = self.columns.saturating_sub(state + GAP + word);
        let (least_name, least_fact) = (name.min(LEAST), fact.min(LEAST));
        let (name, fact) = if beside >= least_fact {
            (name, fact.min(beside))
        } else if name + least_fact <= both {
            (name, least_fact)
        } else if least_name + least_fact <= both {
            (both - least_fact, least_fact)
        } else if least_name + fact.min(1) <= both {
            (least_name, both - least_name)
        } else {
            (both.saturating_sub(fact.min(1)), fact.min(1))
        };
        let last = self.columns.saturating_sub(fact + word);
        Cells {
            name,
            fact,
            fact_at: at.min(last).max(name + state + GAP),
        }
    }
}

/// The cells of a row's name and fact, and the column of the fact.
struct Cells {
    name: usize,
    fact: usize,
    fact_at: usize,
}

/// The cells of the state after a name, with the blank before it.
fn state_cells(parts: &Parts<'_>) -> usize {
    match cells_of(parts.state) {
        0 => 0,
        cells => cells + 1,
    }
}

/// The cells of the word after a fact, with what parts them.
fn word_cells(parts: &Parts<'_>) -> usize {
    match (cells_of(parts.word.text), parts.fact.text.is_empty()) {
        (0, _) => 0,
        (cells, true) => cells,
        (cells, false) => cells + cells_of(WORD_GAP),
    }
}

/// A row's pieces as they are placed, none past its last cell.
struct Row<'a> {
    columns: usize,
    used: usize,
    pieces: Vec<Piece<'a>>,
}

impl<'a> Row<'a> {
    /// Adds `text`, if it fits. If it does not, the row ends there.
    fn push(&mut self, text: &'a str, tone: Tone) {
        let cells = cells_of(text);
        if cells == 0 {
            return;
        }
        if self.used + cells > self.columns {
            self.used = self.columns;
            return;
        }
        self.pieces.push(Piece {
            column: self.used,
            text,
            tone,
        });
        self.used += cells;
    }

    /// Adds `part`, or the start and the end of it that `cut` gives with a `…` between them, in
    /// the match's tone where a match is under it.
    fn cut(&mut self, part: &Part<'a>, cut: Option<(&'a str, &'a str)>, tone: Tone) {
        let Some((head, tail)) = cut else {
            self.found(part, 0..part.text.len(), tone);
            return;
        };
        let hidden = head.len()..part.text.len() - tail.len();
        self.found(part, 0..hidden.start, tone);
        let under =
            |found: &std::ops::Range<usize>| found.start < hidden.end && hidden.start < found.end;
        let matched = part.found.iter().any(under);
        self.push(CUT, if matched { Tone::Match } else { tone });
        self.found(part, hidden.end..part.text.len(), tone);
    }

    /// Adds the bytes `range` of `part`, what matched of them in the match's tone.
    fn found(&mut self, part: &Part<'a>, range: std::ops::Range<usize>, tone: Tone) {
        let mut at = range.start;
        for found in &part.found {
            let (from, to) = (found.start.max(at), found.end.min(range.end));
            if from < to {
                self.push(&part.text[at..from], tone);
                self.push(&part.text[from..to], Tone::Match);
                at = to;
            }
        }
        self.push(&part.text[at..range.end.max(at)], tone);
    }
}

#[cfg(test)]
mod tests;
