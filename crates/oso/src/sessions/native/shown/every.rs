//! A text drawn with every word of it, as a plan is before the person approves it (ADR 0353, "A plan"),
//! and which of its bytes each line drawn is of.
//!
//! Must not depend on: the syntax threads, the editor or the theme.

use std::ops::Range;

use super::{Line, LineStart, Piece, inline, read};

/// What of the text a line drawn is of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Of {
    /// Where the table it is in starts.
    pub table: Option<usize>,
    /// Its bytes, line breaks among them: a line's, or the whole table's for each line of one between
    /// rules. None for an empty line that `shown` puts beside a fence.
    pub bytes: Range<usize>,
}

/// As [`walk`](super::walk) from the start of a text that has ended, but that no word goes: a link's
/// target follows its words, whatever they are, and the language a fence names has a line of its own
/// above the code. A mark that no face, sign or indent would tell once hidden is drawn: a heading's
/// `#`s, and emphasis inside what already has its look.
pub fn walk_every(text: &str, width: usize, mut line: impl FnMut(&[Piece<'_>], Of)) {
    let out = Line {
        every: true,
        inline: inline::Marks::every(),
        ..Line::default()
    };
    let at = LineStart::default();
    read(text, at, (false, width), usize::MAX, out, Some(&mut line));
}
