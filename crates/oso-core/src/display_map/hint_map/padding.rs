//! What a drawn view says of a table's padding, the lines between its columns and the fields that are cut (ADR
//! 0384).
//!
//! Must not depend on: `selection`, `buffer`, `window` or other editor state.

use std::ops::Range;

use super::super::{DisplayPoint, DisplaySnapshot, TabPoint};
use super::{Bytes, Entry, HintMap, Shown};
use crate::sum_tree::Bias;

impl DisplaySnapshot {
    /// Whether it lines up the fields of a table (ADR 0384).
    pub fn has_padding(&self) -> bool {
        self.hints.pads() > 0
    }

    /// The text that a table's cut field hides, if the byte at `offset` is in it (ADR 0384). O(log h).
    pub fn cut_at(&self, offset: usize) -> Option<Range<usize>> {
        let mut cursor = self.hints.tree.cursor::<Bytes>();
        if !self.has_padding() {
            return None;
        }
        cursor.seek(&Bytes(offset + 1), Bias::Left);
        let entry = cursor.prev().then(|| cursor.item()).flatten()?;
        let anchor = cursor.start().0 + entry.gap;
        let cut = anchor..anchor + entry.hides();
        cut.contains(&offset).then_some(cut)
    }

    /// The texts that cut fields hide from `range`'s start on, up to its end, in order.
    pub(crate) fn cuts_in(&self, range: Range<usize>) -> impl Iterator<Item = Range<usize>> {
        (self.hints.from(range.start))
            .take_while(move |(anchor, _)| *anchor < range.end)
            .filter(|(_, entry)| entry.hides() > 0)
            .map(|(anchor, entry)| anchor..anchor + entry.hides())
    }

    /// The same text with none of what the drawn view adds or hides, but what follows `end` on its line, which
    /// shows as one blank. O(log n).
    pub(crate) fn field_alone(&self, end: usize) -> Self {
        let row = self.buffer_point(end).row;
        let line_end = self.buffer_point_to_offset(TabPoint::new(row, usize::MAX), Bias::Left);
        let mut hints = HintMap::default();
        if end < line_end {
            hints.tree.push(Entry {
                gap: end,
                what: Shown::End {
                    hides: line_end - end,
                },
                cells: 1,
                shown: true,
            });
        }
        Self {
            hints,
            // Another field of the line shows other text.
            hint_revision: end as u64 + 1,
            drawn: true,
            ..self.clone()
        }
    }

    /// The same text with none of what the drawn view adds or hides. O(1).
    pub fn undrawn(&self) -> Self {
        Self {
            hints: HintMap::default(),
            hint_revision: 0,
            drawn: false,
            ..self.clone()
        }
    }

    /// Where a cursor at `offset` shows: as [`Self::offset_to_display_point`], but at the end of a
    /// table's field right after its text, before the blanks that line up the next one (ADR 0384).
    pub fn offset_to_cursor_point(&self, offset: usize) -> DisplayPoint {
        let ends_field = self.has_padding()
            && (self.hints.from(offset).next()).is_some_and(|(anchor, entry)| {
                anchor == offset
                    && matches!(
                        entry.what,
                        Shown::Pad {
                            separator: true,
                            ..
                        } | Shown::Pad { arrow: Some(_), .. }
                    )
            });
        if ends_field {
            self.offset_to_end_point(offset)
        } else {
            self.offset_to_display_point(offset)
        }
    }

    /// The separator of a table's fields at `offset`, if it is one that is drawn as a line: as the text has
    /// it, a tab as a space.
    pub fn separator_at(&self, offset: usize) -> Option<char> {
        if !self.has_padding() || self.separators(offset, offset + 1).is_empty() {
            return None;
        }
        let text = self.text_in(offset..offset + 1).next()?;
        text.chars().next().map(|c| if c == '\t' { ' ' } else { c })
    }

    /// The separators from `start` up to `end`, which are drawn as lines between columns.
    pub(in crate::display_map) fn separators(
        &self,
        start: usize,
        end: usize,
    ) -> Vec<(usize, &'static str)> {
        (self.hints.from(start))
            .take_while(|(anchor, _)| *anchor < end)
            .filter(|(_, entry)| {
                matches!(
                    entry.what,
                    Shown::Pad {
                        separator: true,
                        ..
                    }
                )
            })
            .map(|(anchor, _)| (anchor, "│"))
            .collect()
    }

    /// How many cells `cursor` is past the start of what a cut hides, if it is in it.
    pub(crate) fn cells_past_cut(&self, cursor: usize) -> Option<usize> {
        let cut = self.cut_at(cursor)?;
        let column = |offset| self.buffer_point(offset).column;
        Some(column(cursor) - column(cut.start))
    }

    /// The place `past` cells on from `at` in what a cut that starts there hides, or its end; `at` with none.
    pub(crate) fn past_cut(&self, at: usize, past: usize) -> usize {
        let Some(cut) = self.cut_at(at).filter(|cut| cut.start == at) else {
            return at;
        };
        let mut point = self.buffer_point(at);
        point.column += past;
        (self.buffer_point_to_offset(point, Bias::Left)).min(cut.end)
    }
}
