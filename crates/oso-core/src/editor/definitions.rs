//! `imenu`: the current buffer's defuns as a list that completes, with the buffer around the
//! selected one in the preview, and going there (ADR 0190, step 7).
//!
//! Must not depend on: `command` or `keymap`, or the host's window.
//!
//! - The defuns are the worker's where the buffer has them, each row its line, its kind and its
//!   name; elsewhere the lines their heads are on, each row its line and that line's text.
//! - A row is escaped as `*Messages*` escapes one, and the list keeps no history: the rows are
//!   the buffer's text.
//! - The preview is the buffer's, never one's that may hold secrets, as every preview (ADR
//!   0088).

use std::collections::HashSet;
use std::sync::Arc;

use super::Editor;
use super::completion::CompletionStyle;
use super::marks::PlaceList;
use super::messages::row_text;
use crate::buffer::Mode;
use crate::complete::Candidate;
use crate::dune;
use crate::minibuffer::{PromptError, PromptId};
use crate::motion::WalkBudget;
use crate::sexp::{self, Syntax, Table};

/// The most bytes of a name or a line a row shows.
const ROW_BYTES: usize = 200;

/// The most rows listed.
const MAX_ROWS: usize = 10_000;

/// At most [`ROW_BYTES`] of `text`, cut at a character, escaped.
fn shown(text: &str) -> String {
    let mut end = text.len().min(ROW_BYTES);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    row_text(&text[..end])
}

impl Editor {
    /// The current buffer's rows: each with the offset it goes to. Rows that would read the same
    /// are listed once, the first.
    fn definition_rows(&self) -> Vec<(String, usize)> {
        let buffer = self.current().1;
        let text = buffer.text();
        let line_of = |offset: usize| text.offset_to_point(offset).row + 1;
        let mut rows: Vec<(String, usize)> = Vec::new();
        let mut seen = HashSet::new();
        let mut push = |row: String, offset: usize| {
            if seen.insert(row.clone()) {
                rows.push((row, offset));
            }
        };
        if let Some(defuns) = buffer.defuns() {
            for defun in defuns.iter().take(MAX_ROWS) {
                // A name may be a whole type, or hold others: read no more than a row shows.
                let name = defun.name.start..defun.name.end.min(defun.name.start + ROW_BYTES * 4);
                let mut name = text.slice(name).to_string();
                if buffer.mode() == Mode::Dune {
                    name = dune::without_comments(&name);
                }
                // Over several lines, as Objective-C's methods are, it reads as on one.
                let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
                let row = format!(
                    "{}: {} {}",
                    line_of(defun.range.start),
                    defun.kind.label(),
                    shown(&name)
                );
                // A preview may have no name (ADR 0360).
                push(row.trim_end().to_owned(), defun.range.start);
            }
            return rows;
        }
        let display = buffer.display();
        let syntax = Syntax::new(&display, buffer.highlights(), Table::of(buffer.mode()));
        let mut budget = WalkBudget::new();
        for at in sexp::defun_heads(&syntax, MAX_ROWS, &mut budget) {
            let row = text.offset_to_point(at).row;
            let end = text.line_end(row).min(at + ROW_BYTES * 4);
            let line = text.slice(at..end).to_string();
            push(format!("{}: {}", row + 1, shown(line.trim_end())), at);
        }
        rows
    }

    /// Opens a prompt that says `label` and completes over the current buffer's defuns, in the
    /// buffer's order. It keeps no history.
    ///
    /// # Errors
    ///
    /// [`PromptError::Invalid`] with no defun, and [`PromptError::TooDeep`] with as many
    /// prompts open as may be. Nothing changes.
    pub fn open_definition_list(&mut self, label: &str) -> Result<PromptId, PromptError> {
        let rows = self.definition_rows();
        if rows.is_empty() {
            return Err(PromptError::Invalid);
        }
        let buffer = self.current().0.buffer();
        let items: Arc<[Candidate]> = rows
            .iter()
            .map(|(row, _)| Candidate::new(row.as_str(), "", ""))
            .collect();
        // The selected place shows in the window behind the float (ADR 0233).
        let style = CompletionStyle {
            given_order: true,
            takes_input: false,
            preview: false,
            behind: true,
            behind_on_key: false,
        };
        // No history: the rows are this buffer's text.
        let prompt = self.open_completion_as(label, "", items, style)?;
        self.place_list = Some(PlaceList {
            prompt,
            buffer,
            marks: rows,
        });
        // The window behind shows the first place as the float opens (ADR 0233).
        self.fit_behind();
        Ok(prompt)
    }

    /// Goes to the defun that the row `row` of an `imenu` list names, as the current buffer's
    /// defuns are now, with one cursor and the region hidden, and sets the mark where the
    /// cursor was, as `C-.` does. False, with nothing changed, if no defun has that row.
    pub fn go_to_listed_definition(&mut self, row: &str) -> bool {
        let found = self
            .definition_rows()
            .into_iter()
            .find(|(text, _)| text == row);
        let Some((_, offset)) = found else {
            return false;
        };
        self.go_to_keeping_mark(offset);
        true
    }
}

#[cfg(test)]
mod tests;
