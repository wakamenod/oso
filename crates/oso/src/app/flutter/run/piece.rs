//! Text on its way to a run's log, and which of it is errors (ADR 0343, `flutter run`).
//!
//! Must not depend on: processes, threads or the editor; these are functions over text.

use std::fmt;
use std::ops::Range;

/// Whole lines for the log.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) text: String,
    /// The byte ranges of `text` that are errors, in order and apart.
    pub(crate) errors: Vec<Range<usize>>,
}

/// Its sizes, as no text of an app's reaches oso's log.
impl fmt::Debug for Piece {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (bytes, errors) = (self.text.len(), self.errors.len());
        write!(f, "Piece({bytes} bytes, {errors} errors)")
    }
}

impl Piece {
    pub(super) fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    pub(super) fn push_error(&mut self, text: &str) {
        let start = self.text.len();
        self.text.push_str(text);
        match self.errors.last_mut() {
            Some(last) if last.end == start => last.end = self.text.len(),
            _ => self.errors.push(start..self.text.len()),
        }
    }

    /// Takes its first `max` bytes at most out, up to a whole character.
    pub(super) fn take(&mut self, max: usize) -> Self {
        let at = self.text.floor_char_boundary(max);
        let rest = self.text.split_off(at);
        let (mut before, mut after) = (Vec::new(), Vec::new());
        for error in self.errors.drain(..) {
            if error.start < at {
                before.push(error.start..error.end.min(at));
            }
            if error.end > at {
                after.push(error.start.max(at) - at..error.end - at);
            }
        }
        let text = std::mem::replace(&mut self.text, rest);
        self.errors = after;
        Self {
            text,
            errors: before,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_stay_with_their_text_as_it_is_taken_in_pieces() {
        let mut piece = Piece::default();
        piece.push("one\n");
        piece.push_error("bad\n");
        piece.push_error("é!\n");
        piece.push("two\n");
        // The cut falls within the two bytes of `é`.
        let first = piece.take(9);
        let shown = |piece: &Piece| -> Vec<String> {
            (piece.errors.iter())
                .map(|error| piece.text[error.clone()].to_owned())
                .collect()
        };
        assert_eq!(first.text, "one\nbad\n");
        assert_eq!(shown(&first), ["bad\n"]);
        assert_eq!(shown(&piece), ["é!\n"]);
        let rest = piece.take(100);
        assert_eq!(rest.text, "é!\ntwo\n");
        assert_eq!(shown(&rest), ["é!\n"]);
        assert_eq!(piece, Piece::default());
        assert_eq!(format!("{rest:?}"), "Piece(8 bytes, 1 errors)");
    }
}
