//! The start of a line the pass is asked about.
//!
//! Must not depend on: `buffer`, `motion` or `search`; it holds bytes.

use super::HEAD_BYTES;
use crate::indent::Answer;

/// The start of a line asked about: its first bytes past its spaces and tabs.
pub(in crate::indent) struct Head {
    pub(super) bytes: [u8; HEAD_BYTES],
    pub(super) len: usize,
    /// Whether the line's text starts at its start, with no spaces or tabs before it.
    pub(super) flush: bool,
    /// The column the text of an existing line is written at.
    pub(super) column: usize,
}

impl Head {
    /// The start of a line with nothing on it.
    pub(in crate::indent) fn blank() -> Self {
        Self {
            bytes: [0; HEAD_BYTES],
            len: 0,
            flush: true,
            column: 0,
        }
    }

    /// Up to [`HEAD_BYTES`] of the line past its spaces and tabs, with no `\r`: empty if it
    /// is blank.
    pub(in crate::indent) fn text(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    /// The line's text, if it is one word with no blank inside it, or more than this holds
    /// with none: what a heredoc's end could be.
    pub(in crate::indent) fn lone_word(&self) -> Option<&[u8]> {
        let word = self.text().trim_ascii_end();
        let lone = !word.is_empty() && !word.iter().any(|&byte| matches!(byte, b' ' | b'\t'));
        lone.then_some(word)
    }

    /// The first byte past the line's spaces and tabs.
    pub(in crate::indent) fn first(&self) -> Option<u8> {
        self.text().first().copied()
    }

    /// Whether the line's text starts at column 0, with no spaces or tabs before it.
    pub(in crate::indent) fn is_flush(&self) -> bool {
        self.flush
    }

    /// The column an existing line's text is written at.
    pub(in crate::indent) fn column(&self) -> usize {
        self.column
    }

    /// Where the line goes inside a block comment: one that starts with `*` past the comment's
    /// opening column `stars`, if its stars line up; any other line is kept, and the pass moves
    /// it with its comment ([`super::comment`]); a new one goes where the line before is, at `last`.
    pub(in crate::indent) fn in_comment(
        &self,
        new: bool,
        stars: Option<usize>,
        last: usize,
    ) -> Answer {
        match (self.first(), stars) {
            (Some(b'*'), Some(column)) => Answer::Column(column.saturating_add(1)),
            (Some(_), _) if !new => Answer::Keep,
            _ => Answer::Column(last),
        }
    }

    /// Whether the line starts with a `)` or `]`.
    pub(super) fn closes(&self) -> bool {
        matches!(self.first(), Some(b')' | b']'))
    }
}
