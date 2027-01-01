//! Rows of fields as a line reader's language ([`super::line_reader`], ADR 0384): `oso_core::csv`'s reader,
//! by how the text's fields are parted, what its pieces are drawn as, and its names in a fence or an Org
//! block; and which part of a document that only windows ask for is painted.
//!
//! Must not depend on: a rope, buffers, windows or faces.
//!
//! - Its reader keeps a few bytes every few KiB and no tree, so a text may be far larger than others. Its
//!   highlights would not be small, a run for each separator: so only what windows show is painted, and
//!   [`AROUND`] above and below. The rest waits, and is painted once a window shows it.

use std::ops::Range;

use oso_core::csv::{Form, Separator, State, Token};
use oso_core::syntax::{Defun, Highlight};

use super::Document;
use super::highlight::lines;
use super::line_reader::{self, Lines, reader};
use crate::language::Language;

/// How much is painted above and below what a window shows, so that a scrolled line has its colours.
const AROUND: usize = 64 << 10;

/// The reader of rows as `form` says.
pub(super) fn lines_of(form: Form) -> Lines {
    /// As [`lines_of`], once the separator is known.
    fn of<const SEPARATOR: u8>(header: bool) -> Lines {
        if header {
            reader::<State<SEPARATOR, true>>()
        } else {
            reader::<State<SEPARATOR, false>>()
        }
    }
    match form.separator {
        Separator::Comma => of::<b','>(form.header),
        Separator::Semicolon => of::<b';'>(form.header),
        Separator::Tab => of::<b'\t'>(form.header),
        Separator::Bar => of::<b'|'>(form.header),
    }
}

impl<const SEPARATOR: u8, const HEADER: bool> line_reader::Reader for State<SEPARATOR, HEADER> {
    type Definition = Nothing;

    fn read(&mut self, line: &str, mut piece: impl FnMut(Range<usize>, Highlight)) {
        State::read(self, line, |range, token| piece(range, class(token)));
    }

    fn read_definitions(
        &mut self,
        (_, line): (usize, &str),
        _: &mut Vec<Nothing>,
        _: impl FnMut(Nothing),
    ) {
        State::read(self, line, |_, _| {});
    }
}

/// A definition, of which rows have none.
#[derive(Clone, Debug)]
pub(super) enum Nothing {}

impl line_reader::Definition for Nothing {
    type Kind = ();

    fn range(&self) -> &Range<usize> {
        match *self {}
    }

    fn range_mut(&mut self) -> &mut Range<usize> {
        match *self {}
    }

    fn name(&self) -> &Range<usize> {
        match *self {}
    }

    fn name_mut(&mut self) -> &mut Range<usize> {
        match *self {}
    }

    fn kind(&self) {
        match *self {}
    }

    fn listed(self) -> Option<Self> {
        match self {}
    }

    fn defun(&self) -> Defun {
        match *self {}
    }
}

/// What a piece is drawn as.
fn class(token: Token) -> Highlight {
    match token {
        Token::Names => Highlight::Comment,
        Token::Mark => Highlight::Markup,
        Token::Header => Highlight::Strong,
        Token::Number => Highlight::Constant,
    }
}

/// The language that `name`, a fence's or an Org block's in lower case, names, if it is rows of fields.
pub(super) fn named(name: &[u8]) -> Option<Language> {
    let separator = match name {
        b"csv" => Separator::Comma,
        b"tsv" => Separator::Tab,
        _ => return None,
    };
    Some(Language::Csv(Form {
        separator,
        header: true,
    }))
}

impl Document {
    /// The lines painted for `shown`, a range a window shows.
    pub(super) fn around(&self, shown: &Range<usize>) -> Range<usize> {
        if !matches!(self.language, Language::Csv(_)) {
            return lines(&self.text, shown.clone(), self.max_piece);
        }
        let near = shown.start.saturating_sub(AROUND)..shown.end.saturating_add(AROUND);
        lines(
            &self.text,
            near.start..near.end.min(self.text.len()),
            self.max_piece,
        )
    }

    /// The first of `pending` to paint though no window shows it, if its language is painted whole.
    pub(super) fn unseen(&self, pending: &[Range<usize>]) -> Option<Range<usize>> {
        let whole = !matches!(self.language, Language::Csv(_));
        pending.first().filter(|_| whole).cloned()
    }
}

#[cfg(test)]
mod tests;
