//! Where the parts of a row that picks a file or a buffer go: its name, its fact in a column the
//! rows shown share, and its word after that, cut where the row is narrow so that what decides
//! something goes last (ADR 0330).
//!
//! Must not depend on: `editor`, `command` or `keymap`; it places text in cells.
//!
//! The third column goes first, where the fact would have fewer than [`BESIDE_THIRD`] cells for
//! it. The fact and the name are cut in their middle, the fact first, each down to [`LEAST`] cells.
//! Then the fact goes on to a `…` alone, which stays so that a match under it can be told. The
//! name's state and its word stay, but for a word that gives way.

use super::CUT;
use super::cut::{cells_of, cut_halves, cut_middle, cut_to};
use crate::complete::picked::{Part, Parts, WORD_GAP};
use crate::complete::{Candidate, Candidates, Query};

/// The cells a name and a fact keep while the other can give some.
const LEAST: usize = 16;

/// The cells a fact keeps beside a third column, or all of a shorter one.
const BESIDE_THIRD: usize = 20;

/// The fewest cells between a name and its fact, and between the fact and a third column.
const GAP: usize = 2;

/// What a piece of a row is, for its face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// The name.
    Name,
    /// The state after a name, as a lock's `%`, which may be drawn as an image.
    State,
    /// The fact, the word after it, and the third column.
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
    /// Where the third column starts and its cells, if it has room.
    third: Option<(usize, usize)>,
}

impl PickedRows {
    /// The columns of the first `rows` rows shown of `candidates`, each of `columns` cells, or
    /// `None` if none of them picks a file or a buffer. The facts start after the longest name,
    /// at most halfway across, and the third column after the longest row that has room for it.
    pub fn of(candidates: &Candidates, rows: usize, columns: usize) -> Option<Self> {
        let nothing = Query::default();
        let shown: Vec<Parts<'_>> = (candidates.shown(rows))
            .filter_map(|(_, candidate)| Parts::of(candidate, &nothing))
            .collect();
        let named = |parts: &Parts<'_>| cells_of(parts.name.text) + state_cells(parts) + GAP;
        let fact = shown.iter().map(named).max()?.min(columns / 2);
        let with_third = || shown.iter().filter(|parts| !parts.third.is_empty());
        let width = with_third().map(|parts| cells_of(parts.third)).max();
        let third = width.and_then(|width| {
            let last = columns.checked_sub(width)?;
            let said = |parts: &Parts<'_>| cells_of(parts.fact.text) + word_cells(parts) + GAP;
            let longest = with_third().map(said).max()?;
            let past = with_third().map(|parts| fact.max(named(parts)) + said(parts));
            let at = past.filter(|at| *at <= last).max().unwrap_or(0);
            let at = at.max(fact + longest).min(last);
            (at >= fact + longest.min(BESIDE_THIRD + GAP)).then_some((at, width))
        });
        Some(Self {
            columns,
            fact,
            third,
        })
    }

    /// The pieces of `candidate`'s row, with what `query` matched, from the first column on, or
    /// `None` if its row is another kind.
    pub fn pieces<'a>(&self, candidate: &'a Candidate, query: &Query) -> Option<Vec<Piece<'a>>> {
        let mut parts = Parts::of(candidate, query)?;
        let third = self.third_of(&parts);
        let columns = third.map_or(self.columns, |(at, _)| at - GAP);
        let cells = self.cells(&mut parts, columns);
        let mut row = Row {
            columns: self.columns,
            used: 0,
            pieces: Vec::new(),
        };
        let name = if parts.in_column {
            let (shown, cut) = cut_to(parts.name.text, cells.name);
            (!cut.is_empty()).then_some((shown, ""))
        } else {
            cut_middle(parts.name.text, cells.name)
        };
        row.cut(&parts.name, name, Tone::Name);
        if !parts.state.is_empty() {
            row.used += 1;
            row.push(parts.state, Tone::State);
        }
        if !(parts.fact.text.is_empty() && parts.word.text.is_empty()) {
            row.used = cells.fact_at.max(row.used + GAP);
            row.cut(
                &parts.fact,
                cut_halves(parts.fact.text, cells.fact),
                Tone::Fact,
            );
            if !parts.fact.text.is_empty() && !parts.word.text.is_empty() {
                row.push(WORD_GAP, Tone::Fact);
            }
            let room = columns.saturating_sub(row.used);
            let (shown, cut) = cut_to(parts.word.text, room);
            let cut = (!cut.is_empty()).then_some((shown, ""));
            row.cut(&parts.word, cut, Tone::Fact);
        }
        if let Some((at, width)) = third {
            row.used = at + width.saturating_sub(cells_of(parts.third));
            row.push(parts.third, Tone::Fact);
        }
        Some(row.pieces)
    }

    /// Where the third column is and its cells, if the row of `parts` has a text for it and it
    /// leaves the name whole and the fact enough.
    fn third_of(&self, parts: &Parts<'_>) -> Option<(usize, usize)> {
        let name = cells_of(parts.name.text) + state_cells(parts);
        let fact = cells_of(parts.fact.text).min(BESIDE_THIRD) + word_cells(parts);
        let needed = self.fact.max(name + GAP) + fact + GAP;
        (self.third).filter(|(at, _)| !parts.third.is_empty() && needed <= *at)
    }

    /// The cells the name and the fact of `parts` have in `columns`, and where the fact starts.
    /// A word that gives way is taken out where the fact would be cut for it, and a fact that is
    /// whole or not there where the name would be.
    fn cells(&self, parts: &mut Parts<'_>, columns: usize) -> Cells {
        let state = state_cells(parts);
        let mut name = cells_of(parts.name.text);
        // A name that keeps its fact in the rows' column ends where that column starts.
        if parts.in_column {
            name = name.min(self.fact.saturating_sub(state + GAP).max(LEAST));
        }
        let at = self.fact.max(name + state + GAP);
        if parts.gives_way && at + cells_of(parts.fact.text) + word_cells(parts) > columns {
            parts.word = Part::default();
        }
        let beside = cells_of(parts.fact.text) + word_cells(parts);
        if parts.whole && name + state + GAP + beside > columns {
            parts.fact = Part::default();
        }
        let fact = cells_of(parts.fact.text);
        let gap = if fact + word_cells(parts) == 0 {
            0
        } else {
            GAP
        };
        // A word is cut only where not even a `…` each for the name and the fact would be left.
        let word = word_cells(parts).min(columns.saturating_sub(state + gap + 2));
        // What is left to both.
        let both = columns.saturating_sub(state + gap + word);
        let (least_name, least_fact) = (name.min(LEAST), fact.min(LEAST));
        let (name, fact) = if at + least_fact + word <= columns {
            (name, fact.min(columns - at - word))
        } else if name + least_fact <= both {
            (name, least_fact)
        } else if least_name + least_fact <= both {
            (both - least_fact, least_fact)
        } else if least_name + fact.min(1) <= both {
            (least_name, both - least_name)
        } else {
            (both.saturating_sub(fact.min(1)), fact.min(1))
        };
        let last = columns.saturating_sub(fact + word);
        Cells {
            name,
            fact,
            fact_at: at.min(last).max(name + state + gap),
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
