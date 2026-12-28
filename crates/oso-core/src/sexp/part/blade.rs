//! What a place in a Blade template is in, and what its pieces are to expressions (ADR 0372).
//!
//! Must not depend on: `editor`, `window` or `command`; it reads a display snapshot.
//!
//! - A directive with an end is an opening bracket, and its end the closing one. Any other piece is one
//!   expression, and a comment none.
//! - The text is read from its start, as what a place is in depends on all before it.

use std::ops::Range;

use super::{LOOKBACK, Parts};
use crate::blade::{self, Kind, Piece};
use crate::display_map::DisplaySnapshot;
use crate::motion::WalkBudget;
use crate::sexp::{ScanError, Syntax, Table, Within, charge};

/// How many bytes read cost as one read as expressions.
const SHARE: usize = 16;

/// What a piece of a template is to expressions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::sexp) enum Mark {
    /// A directive that has an end.
    Enter,
    /// The end of one, or of the piece that is read.
    Leave,
    Atom,
    Comment,
}

impl Mark {
    /// What it is going backward.
    pub(in crate::sexp) fn back(self) -> Self {
        match self {
            Self::Enter => Self::Leave,
            Self::Leave => Self::Enter,
            other => other,
        }
    }
}

/// The text, if it is no longer than what is read.
fn text_of(display: &DisplaySnapshot, budget: &mut WalkBudget) -> Result<String, ScanError> {
    let len = display.len();
    charge(
        budget,
        if len > LOOKBACK {
            usize::MAX
        } else {
            len / SHARE
        },
    )?;
    let mut text = String::with_capacity(len);
    text.extend(display.text_in(0..len));
    Ok(text)
}

/// The pieces a reader passes in the HTML of a template, in order; none in any other text.
pub(in crate::sexp) fn marks(
    syntax: &Syntax<'_>,
    budget: &mut WalkBudget,
) -> Result<Vec<(Range<usize>, Mark)>, ScanError> {
    if syntax.table != Table::BladeHtml {
        return Ok(Vec::new());
    }
    let text = text_of(syntax.display, budget)?;
    let pieces = blade::pieces(&text);
    let mut marks: Vec<_> = (pieces.iter())
        .map(|piece| {
            let comment = piece.kind == Kind::Comment;
            let mark = if comment { Mark::Comment } else { Mark::Atom };
            (piece.range.clone(), mark)
        })
        .collect();
    for (open, close) in blade::pairs(&text, &pieces) {
        marks[open].1 = Mark::Enter;
        marks[close].1 = Mark::Leave;
    }
    Ok(marks)
}

/// The piece that `offset` is in, between what it starts and ends with.
fn piece_at(pieces: &[Piece], offset: usize) -> Option<&Piece> {
    let after = pieces.partition_point(|piece| piece.inner.start <= offset);
    let piece = &pieces[after.checked_sub(1)?];
    (offset <= piece.inner.end).then_some(piece)
}

impl Parts {
    /// `syntax`, a template's, as the piece that holds `offset` is read: PHP no further than the piece
    /// goes, or HTML.
    pub(super) fn blade<'a>(
        &mut self,
        syntax: &Syntax<'a>,
        offset: usize,
    ) -> Result<Syntax<'a>, ScanError> {
        let pieces = match self.blade.take() {
            Some(pieces) => pieces,
            None => blade::pieces(&text_of(syntax.display, &mut self.budget)?),
        };
        let pieces = self.blade.insert(pieces);
        let piece = piece_at(pieces, offset);
        let code = piece.filter(|piece| piece.code().is_some());
        let table = match piece {
            _ if code.is_some() => Table::Php,
            // An `@verbatim` holds another language's templates.
            Some(piece) if piece.kind == Kind::Text => Table::Html,
            _ => Table::BladeHtml,
        };
        Ok(Syntax {
            table,
            // They tell nothing of Blade yet.
            highlights: None,
            within: code.map(|piece| Within {
                start: piece.inner.start,
                end: piece.inner.end,
                outer_start: piece.range.start,
                outer_end: piece.range.end,
            }),
            ..*syntax
        })
    }
}

#[cfg(test)]
mod tests;
