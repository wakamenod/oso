//! Where in a field an offset of a text in columns is (ADR 0384), for typing there.
//!
//! Must not depend on: anything of the editor's; it is fed a text's bytes.

use super::Separator;

/// What was read up to an offset.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    /// At a field's start, where a `"` opens it.
    #[default]
    Start,
    /// In a field with no quotes around it, or past the quote that closed it.
    Bare,
    /// Between a field's quotes.
    Quoted,
    /// After a `"` between a field's quotes: it closes the field, or is the first of two.
    Quote,
}

impl Place {
    /// Where the text goes on past `bytes`, read from here, as the reader reads them.
    pub(crate) fn past(self, bytes: &[u8], separator: Option<Separator>) -> Self {
        let separator = separator.map(Separator::byte);
        (bytes.iter()).fold(self, |place, &byte| place.past_byte(byte, separator))
    }

    /// Where the text goes on past one byte of it, with the separator's byte.
    pub(super) fn past_byte(self, byte: u8, separator: Option<u8>) -> Self {
        match (self, byte) {
            (Self::Quoted, b'"') => Self::Quote,
            (Self::Quoted, _) | (Self::Start | Self::Quote, b'"') => Self::Quoted,
            (_, b'\n') => Self::Start,
            _ if Some(byte) == separator => Self::Start,
            _ => Self::Bare,
        }
    }
}
