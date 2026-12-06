//! A listing's marks (ADR 0134): what a row's first character says of it, and the change of
//! that character and its faces in place, which moves no cursor.
//!
//! Must not depend on: `command` or `keymap`, or the host's threads or files; the host keeps
//! which names are marked and says which rows change.

use super::super::Editor;
use super::{Listing, is_listing};
use crate::buffer::{Buffer, BufferId, Replacement};
use crate::syntax::Highlight;

/// What a row's first character says of it (ADR 0134).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowState {
    /// A space.
    #[default]
    Unmarked,
    /// `*`, as `m` marks it.
    Marked,
    /// `D`, flagged for deletion, as `d` flags it.
    Flagged,
}

impl RowState {
    /// The character a row in this state starts with.
    pub fn mark(self) -> char {
        match self {
            Self::Unmarked => ' ',
            Self::Marked => '*',
            Self::Flagged => 'D',
        }
    }
}

/// A row whose mark changes (ADR 0134): its line, its state now, and the face of its name, of
/// `name_len` bytes, which an unmarked row takes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowMark {
    pub line: usize,
    pub state: RowState,
    pub face: Option<Highlight>,
    pub name_len: usize,
}

impl Editor {
    /// Marks, flags or unmarks `rows` of the listing `id` in place: each row's first character
    /// becomes `*`, `D` or a space, in the mark's or the flag's face, and its name takes the
    /// marked or flagged face or its own back. `marked` and `flagged` are how many rows are
    /// marked and flagged now, which the modeline says. No cursor moves and no undo; O(log n) a
    /// row. A line that is no row's, or out of the text, is left alone.
    pub fn set_listing_marks(
        &mut self,
        id: BufferId,
        rows: &[RowMark],
        (marked, flagged): (usize, usize),
    ) {
        let Some(record) = self.listings.records.get(&id).cloned() else {
            return;
        };
        // A mark waits while the names are being edited, as the host's text does.
        let Some(buffer) =
            (self.buffer(id)).filter(|buffer| is_listing(buffer) && !buffer.has_fields())
        else {
            return;
        };
        let text = buffer.text();
        let first = record.header_lines;
        let last = first + record.rows;
        let rows: Vec<(usize, &RowMark)> = rows
            .iter()
            .filter(|row| (first..last).contains(&row.line) && text.line_len(row.line) > 0)
            .map(|row| (text.line_start(row.line), row))
            .collect();
        let edits: Vec<Replacement<'_>> = rows
            .iter()
            .map(|(start, row)| Replacement {
                range: *start..start + 1,
                text: match row.state {
                    RowState::Unmarked => " ",
                    RowState::Marked => "*",
                    RowState::Flagged => "D",
                },
            })
            .collect();
        let names: Vec<(usize, usize, &RowMark)> = rows
            .iter()
            .map(|(start, row)| (*start, record.name_start(text, row.line), *row))
            .collect();
        let staged = buffer.stage_internal(&edits);
        // The highlights go around the edit, which keeps no generated ones: each mark is one
        // byte for one, so they cover the text after it as before.
        let highlights = self
            .buffer_mut(id)
            .and_then(Buffer::take_generated_highlights);
        if let Some(staged) = staged {
            let views = self.moved_views(id, &staged.display(), staged.steps(), staged.rewrap());
            if let Some(buffer) = self.buffer_mut(id) {
                buffer.commit_internal(staged);
            }
            self.commit_views(id, views);
        }
        let Some(buffer) = self.buffer_mut(id) else {
            return;
        };
        if let Some(mut highlights) = highlights {
            for (start, name, row) in names {
                let (mark, face) = match row.state {
                    RowState::Unmarked => (None, row.face),
                    RowState::Marked => (Some(Highlight::DiredMark), Some(Highlight::DiredMarked)),
                    RowState::Flagged => {
                        (Some(Highlight::DiredFlagged), Some(Highlight::DiredFlagged))
                    }
                };
                highlights.replace(start..start + 1, [(1, mark)]);
                highlights.replace(name..name + row.name_len, [(row.name_len, face)]);
            }
            let _ = buffer.set_generated_highlights(highlights);
        }
        let record = Listing {
            marked,
            flagged,
            ..record
        };
        buffer.set_mode_note(record.note());
        self.listings.records.insert(id, record);
    }
}
