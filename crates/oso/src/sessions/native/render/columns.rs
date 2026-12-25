//! The columns of a tool's row after its mark and icon (ADR 0327): the tool's name, what came of
//! the call, then what it works on and what more is said of it.
//!
//! Must not depend on: the theme, the UI or what a tool is; plain functions over words.
//!
//! ```text
//! Read     48 lines   src/main.rs
//! Bash     error      cargo clippy --workspace · outside the project
//! ```
//!
//! - The columns count from the name's first cell, so that a nested row has them too. A name or a
//!   result longer than its column moves the rest of its own row, two cells apart.
//! - In a narrow window the same stand in the same order, two cells apart.
//! - Nothing stands before a column that is empty to the row's end: no row ends in spaces.

use oso_core::minibuffer::{cells_of, cut_to};

use super::{Face, Rendered};

/// The cells of the name's column, and of the result's after it.
const NAME: usize = 9;
const RESULT: usize = 11;
/// The fewest cells between two columns.
const APART: usize = 2;
/// The fewest cells of a window in which the rows stand in columns.
const WIDE: usize = 60;
/// What stands between what a call works on and each thing more said of it.
const BETWEEN: &str = " · ";

/// What a tool's row says.
#[derive(Debug, Default)]
pub(super) struct Columns {
    pub(super) name: String,
    /// What came of the call, in a word or two of oso's, and its face.
    pub(super) result: Option<(String, Option<Face>)>,
    /// What it works on.
    pub(super) target: String,
    /// What it works on is cut for the window's width, so that all the row says is on one line.
    pub(super) cut: bool,
    /// The path of the one file it works on, whose icon stands before it (ADR 0355).
    pub(super) file: Option<String>,
    /// What more is said of it.
    pub(super) after: Vec<(String, Option<Face>)>,
    /// The faces of the name and of what it works on, when they are not a tool's: a thought's row
    /// stands in the same columns.
    pub(super) faces: Option<(Face, Face)>,
}

impl Columns {
    /// Puts the row's words at the end of `out`, whose line has `before` cells already, for a
    /// window `width` cells wide, or of no width yet.
    pub(super) fn put(&self, out: &mut Rendered, before: usize, width: usize) {
        // Another width may have it in columns, or not.
        out.fitted = true;
        let wide = width == 0 || width >= WIDE;
        let start = |column: usize, end: usize| match wide {
            true => column.max(end + APART),
            false => end + APART,
        };
        let (name, works_on) = self.faces.unwrap_or((Face::Tool, Face::Dim));
        out.put(&self.name, Some(name));
        let mut end = cells_of(&self.name);
        if let Some((result, face)) = &self.result {
            let at = start(NAME, end);
            out.put(&" ".repeat(at - end), None);
            out.put(result, *face);
            end = at + cells_of(result);
        }
        let at = start(NAME + RESULT, end);
        let after = (self.after.iter()).map(|(text, _)| cells_of(BETWEEN) + cells_of(text));
        let target = match self.cut {
            true => fitted(
                &self.target,
                width.saturating_sub(before + at + after.sum::<usize>()),
            ),
            false => self.target.clone(),
        };
        let mut apart = " ".repeat(at - end);
        if !target.is_empty() {
            out.put(&apart, None);
            if let Some(path) = &self.file {
                out.file_icon(path);
            }
            out.put(&target, Some(works_on));
            BETWEEN.clone_into(&mut apart);
        }
        for (text, face) in &self.after {
            out.put(&apart, Some(Face::Dim));
            out.put(text, *face);
            BETWEEN.clone_into(&mut apart);
        }
    }
}

/// `text` in `room` cells, cut with `…`: nothing where not even a character and that fit.
fn fitted(text: &str, room: usize) -> String {
    if room < 2 {
        return String::new();
    }
    let (kept, cut) = cut_to(text, room);
    format!("{kept}{cut}")
}

#[cfg(test)]
mod tests;
