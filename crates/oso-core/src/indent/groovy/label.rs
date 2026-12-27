//! Where the statements after a label go, as after a test's `when:` (ADR 0363): each stays where it is
//! written, at the label's column or one level in, so that reindenting a file keeps either way.
//!
//! Must not depend on: `buffer`; it knows columns alone.

use crate::indent::pass::{is_word_byte, starts_with_word};

/// The lines after a label, up to the next one of its block or the block's closer.
#[derive(Clone, Copy, Debug)]
pub(super) struct Labelled {
    /// The label's column as the command leaves it.
    column: usize,
    /// The label's column as written.
    written: usize,
    /// The columns of the first statement and of the one at hand, as the command leaves them.
    first: Option<usize>,
    last: Option<usize>,
}

impl Labelled {
    /// The lines after a label at `column`, written at `written`.
    pub(super) fn new(column: usize, written: usize) -> Self {
        Self {
            column,
            written,
            first: None,
            last: None,
        }
    }

    /// A statement starts at `column`.
    pub(super) fn starts(&mut self, column: usize) {
        self.first.get_or_insert(column);
        self.last = Some(column);
    }

    /// The column of a statement written at `written`, with levels of `size` columns.
    pub(super) fn existing(&self, written: usize, size: usize) -> usize {
        match written.checked_sub(self.written) {
            Some(0) => self.column,
            Some(past) if past == size => self.column.saturating_add(size),
            _ => self.first.unwrap_or(self.column),
        }
    }

    /// The column of a new line.
    pub(super) fn new_line(&self) -> usize {
        self.last.unwrap_or(self.column)
    }
}

/// Whether a line that starts with `text` starts with a label.
pub(super) fn is_label(text: &[u8]) -> bool {
    let name = text.iter().take_while(|&&byte| is_word_byte(byte)).count();
    let after = &text[name..];
    name > 0
        && !text[0].is_ascii_digit()
        && &text[..name] != b"default"
        && after.starts_with(b":")
        && !after.starts_with(b"::")
}

/// Whether `text` starts a `switch`'s `case` or its `default`.
pub(super) fn is_case(text: &[u8]) -> bool {
    starts_with_word(text, b"case")
        || (starts_with_word(text, b"default")
            && matches!(
                text[7..].trim_ascii_start(),
                [] | [b':', ..] | [b'-', b'>', ..]
            ))
}
