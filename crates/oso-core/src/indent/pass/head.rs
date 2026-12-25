//! The start of a line the pass is asked about.
//!
//! Must not depend on: `buffer`, `motion` or `search`; it holds bytes.

use super::HEAD_BYTES;

/// The start of a line asked about: its first bytes past its spaces and tabs.
pub(in crate::indent) struct Head {
    pub(super) bytes: [u8; HEAD_BYTES],
    pub(super) len: usize,
    /// Whether the line's text starts at its start, with no spaces or tabs before it.
    pub(super) flush: bool,
}

impl Head {
    /// The start of a line with nothing on it.
    pub(in crate::indent) fn blank() -> Self {
        Self {
            bytes: [0; HEAD_BYTES],
            len: 0,
            flush: true,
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

    /// Whether the line starts with a `)` or `]`.
    pub(super) fn closes(&self) -> bool {
        matches!(self.first(), Some(b')' | b']'))
    }
}
