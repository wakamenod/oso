//! Moves what a line reader's table keeps, line starts, ranges and definitions, through a batch of
//! edits.
//!
//! Must not depend on: the text, or a language's reader but for what [`Definition`] says.

use std::ops::Range;

use oso_core::syntax::Splice;

use super::Definition;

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

/// Moves definitions, in any order, through a batch of edits.
pub(super) fn map_definitions<'a, D: Definition + 'a>(
    definitions: impl Iterator<Item = &'a mut D>,
    splices: &[Splice],
) {
    let (Some(first), Some(last)) = (splices.first(), splices.last()) else {
        return;
    };
    let last_end = last.start + last.old_len;
    let mut delta = 0;
    let deltas: Vec<isize> = std::iter::once(0)
        .chain(splices.iter().map(|splice| {
            delta += splice.new_len as isize - splice.old_len as isize;
            delta
        }))
        .collect();
    let map = |range: &Range<usize>| {
        let start = follow(splices, &deltas, range.start, true);
        start..follow(splices, &deltas, range.end, false).max(start)
    };
    let shift = |range: &Range<usize>| {
        range.start.saturating_add_signed(delta)..range.end.saturating_add_signed(delta)
    };
    for definition in definitions {
        // Most are before all the edits, or after them. A name lies in its definition.
        let range = definition.range();
        if range.end < first.start {
            continue;
        }
        if range.start > last_end {
            *definition.range_mut() = shift(definition.range());
            *definition.name_mut() = shift(definition.name());
            continue;
        }
        *definition.range_mut() = map(definition.range());
        *definition.name_mut() = map(definition.name());
    }
}

/// Where a range's start or end at `offset` is after `splices`, whose change in all before each is in
/// `deltas`: past an edit that holds a start, and before one that holds an end.
fn follow(splices: &[Splice], deltas: &[isize], offset: usize, is_start: bool) -> usize {
    // Text put in at a range's start or end is the edit's own, not the range's.
    let at = splices.partition_point(|splice| {
        (is_start || splice.start < offset) && splice.start + splice.old_len <= offset
    });
    let shifted = |offset: usize| offset.saturating_add_signed(deltas[at]);
    match splices.get(at).filter(|splice| splice.start < offset) {
        Some(splice) if is_start => shifted(splice.start) + splice.new_len,
        Some(splice) => shifted(splice.start),
        None => shifted(offset),
    }
}
