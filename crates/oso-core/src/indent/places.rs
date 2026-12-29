//! The columns a line could take, where the indentation is what the program means: Python's (ADR
//! 0347) and Haskell's (ADR 0375). `TAB` and `DEL` go through them.
//!
//! Must not depend on: `buffer` or `editor`; it runs the rules' own pass over a rope.

use super::haskell::Haskell;
use super::pass::{self, Lexer};
use super::python::Python;
use super::{Budget, Settings};
use crate::rope::Rope;

/// The columns one line could take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Places {
    /// Those `TAB` cycles it through, the likeliest first: in Python one in a bracket or after a `\`.
    pub(crate) stops: Vec<usize>,
    /// Those `DEL` goes back through, whatever the line starts with.
    pub(crate) levels: Vec<usize>,
    /// If it starts with Python's `else` or another clause's word, those of the blocks that can take
    /// it, the nearest first.
    pub(crate) clause: Vec<usize>,
}

/// The places of each of `rows`, ascending, in one pass: none inside a string, or past the
/// reach or the budget.
pub(crate) type PlacesOf = fn(&Rope, Settings, &[usize], &mut Budget) -> Vec<Option<Places>>;

pub(crate) fn python_places(
    rope: &Rope,
    settings: Settings,
    rows: &[usize],
    budget: &mut Budget,
) -> Vec<Option<Places>> {
    of_rows(rope, settings, rows, budget, Python::places)
}

/// Of Haskell's lines, none inside a comment either.
pub(crate) fn haskell_places(
    rope: &Rope,
    settings: Settings,
    rows: &[usize],
    budget: &mut Budget,
) -> Vec<Option<Places>> {
    of_rows(rope, settings, rows, budget, Haskell::places)
}

fn of_rows<L: Lexer>(
    rope: &Rope,
    settings: Settings,
    rows: &[usize],
    budget: &mut Budget,
    places: fn(&L, &[u8]) -> Option<Places>,
) -> Vec<Option<Places>> {
    let mut pass = None;
    rows.iter()
        .map(|&row| {
            let at = rope.line_start(row);
            let mut reached = pass::pass_at::<L>(rope, settings, at, pass.take(), false, budget)?;
            let head = reached.head(settings, budget);
            let places = head.and_then(|head| places(&reached.lexer, head.text()));
            pass = Some(reached);
            places
        })
        .collect()
}
