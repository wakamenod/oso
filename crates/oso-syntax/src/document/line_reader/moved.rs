//! Moves what a line reader's table keeps, line starts, ranges and definitions, through a batch of
//! edits.
//!
//! Must not depend on: the text, or a language's reader but for what [`Definition`] says.

use oso_core::syntax::Splice;

use super::Definition;
use crate::pending::Mapper;

/// Moves line starts and the ends of ranges through a batch of edits, one pass for them all.
pub(super) struct Moved<'a> {
    splices: std::iter::Peekable<std::slice::Iter<'a, Splice>>,
    delta: isize,
}

impl<'a> Moved<'a> {
    pub(super) fn new(splices: &'a [Splice]) -> Self {
        Self {
            splices: splices.iter().peekable(),
            delta: 0,
        }
    }

    /// Passes the edits that end before `offset`, and gives the one that holds it, or ends or
    /// starts at it, if any.
    fn at(&mut self, offset: usize) -> Option<&'a Splice> {
        while let Some(splice) = self
            .splices
            .next_if(|splice| splice.start + splice.old_len < offset)
        {
            self.delta += splice.new_len as isize - splice.old_len as isize;
        }
        self.splices
            .peek()
            .copied()
            .filter(|splice| splice.start <= offset)
    }

    /// Where a line's start is after the batch, and none if the edits took the line break before
    /// it. What is put in at a line's start comes after it.
    pub(super) fn line_start(&mut self, offset: usize) -> Option<usize> {
        match self.at(offset) {
            Some(splice) if splice.start < offset => None,
            _ => Some(offset.saturating_add_signed(self.delta)),
        }
    }

    /// Where `offset` is, before what an edit that holds it put in.
    pub(super) fn before(&mut self, offset: usize) -> usize {
        let start = self.at(offset).map_or(offset, |splice| splice.start);
        start.saturating_add_signed(self.delta)
    }

    /// Where `offset` is, past what an edit that holds it put in.
    pub(super) fn after(&mut self, offset: usize) -> usize {
        match self.at(offset) {
            Some(splice) => splice.start.saturating_add_signed(self.delta) + splice.new_len,
            None => offset.saturating_add_signed(self.delta),
        }
    }
}

/// Moves definitions, ascending, through a batch of edits.
pub(super) fn map_definitions<'a, D: Definition + 'a>(
    definitions: impl Iterator<Item = &'a mut D>,
    splices: &[Splice],
) {
    let of = || Mapper::new(splices);
    let (mut starts, mut ends, mut names, mut name_ends) = (of(), of(), of(), of());
    for definition in definitions {
        let start = starts.start(definition.range().start);
        *definition.range_mut() = start..ends.end(definition.range().end).max(start);
        let name = names.start(definition.name().start);
        *definition.name_mut() = name..name_ends.end(definition.name().end).max(name);
    }
}
