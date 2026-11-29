//! Each section's hunks, as its rows are pushed (ADR 0201): a hunk's lines from its
//! header to its last line, card or filler row, so that the hunk a row is in and the lines a
//! hunk takes are found by halving, whatever a file's hunks and comments.
//!
//! Must not depend on: `editor`, `buffer` or anything outside the review, or I/O.

use std::ops::Range;

use super::{RowKind, Rows, Section};

impl Section {
    /// Keeps the hunks' lines up to date as `lines` lines of `kind` are pushed after the rest.
    pub(super) fn index_hunk(&mut self, kind: RowKind, lines: usize) {
        let start = u32::try_from(self.lines).unwrap_or(u32::MAX);
        let end = u32::try_from(self.lines + lines).unwrap_or(u32::MAX);
        let open = |section: &mut Section, hunk: usize| {
            let hunk = u32::try_from(hunk).unwrap_or(u32::MAX);
            section.hunks.push((hunk, start..end));
            section.in_hunk = true;
        };
        match kind {
            RowKind::Hunk { hunk } => open(self, hunk),
            // A hunk's lines with no header before them, as two panes of whole files show
            // them, start it; the lines of the hunk open last go on it.
            RowKind::Lines { hunk, .. } => match self.hunks.last_mut() {
                Some((at, lines)) if self.in_hunk && u32::try_from(hunk).ok() == Some(*at) => {
                    lines.end = end;
                }
                _ => open(self, hunk),
            },
            RowKind::Label { .. } | RowKind::Card { .. } | RowKind::Filler if self.in_hunk => {
                if let Some((_, lines)) = self.hunks.last_mut() {
                    lines.end = end;
                }
            }
            _ => self.in_hunk = false,
        }
    }
}

impl Rows {
    /// The file and the hunk line `line` is in: a hunk's header, its lines, and the cards and
    /// filler rows among and after them; `None` for a row between hunks (ADR 0201).
    /// O(log of files and hunks).
    pub(crate) fn hunk_at(&self, line: usize) -> Option<(&[u8], usize)> {
        let (index, local) = self.section(line)?;
        let section = &self.sections[index];
        let local = u32::try_from(local).ok()?;
        let at = section
            .hunks
            .partition_point(|(_, lines)| lines.start <= local);
        let (hunk, lines) = section.hunks.get(at.checked_sub(1)?)?;
        lines
            .contains(&local)
            .then_some((&section.path[..], *hunk as usize))
    }

    /// The first line after `line` (`forward`) or before it that starts a hunk. O(log of files
    /// and hunks), and the files with no hunk passed.
    pub(super) fn seek_hunk(&self, line: usize, forward: bool) -> Option<usize> {
        let start_of = |index: usize, local: u32| self.starts[index] + local as usize;
        if forward {
            let (first, local) = self.section(line)?;
            let local = u32::try_from(local).unwrap_or(u32::MAX);
            (first..self.sections.len()).find_map(|index| {
                let hunks = &self.sections[index].hunks;
                let from = if index == first {
                    hunks.partition_point(|(_, lines)| lines.start <= local)
                } else {
                    0
                };
                hunks
                    .get(from)
                    .map(|(_, lines)| start_of(index, lines.start))
            })
        } else {
            let (last, local) = match self.section(line) {
                Some((index, local)) => (index, u32::try_from(local).unwrap_or(u32::MAX)),
                None => (self.sections.len().checked_sub(1)?, u32::MAX),
            };
            (0..=last).rev().find_map(|index| {
                let hunks = &self.sections[index].hunks;
                let to = if index == last {
                    hunks.partition_point(|(_, lines)| lines.start < local)
                } else {
                    hunks.len()
                };
                let (_, lines) = hunks.get(to.checked_sub(1)?)?;
                Some(start_of(index, lines.start))
            })
        }
    }

    /// The first hunk the rows show, and its file. O(files).
    pub(crate) fn first_hunk(&self) -> Option<(&[u8], usize)> {
        self.sections.iter().find_map(|section| {
            let (hunk, _) = section.hunks.first()?;
            Some((&section.path[..], *hunk as usize))
        })
    }

    /// Where hunk `hunk` of the file at `path` is among all the hunks the rows show, counted
    /// from 1, and how many they show: what a modeline says of the current hunk (ADR 0201).
    /// O(files), one addition each, and O(log hunks) for the file.
    pub(crate) fn hunk_number(&self, path: &[u8], hunk: usize) -> Option<(usize, usize)> {
        let index = self.section_of(path)?;
        let hunks = &self.sections[index].hunks;
        let hunk = u32::try_from(hunk).ok()?;
        let at = hunks.partition_point(|(at, _)| *at < hunk);
        (hunks.get(at)?.0 == hunk).then_some(())?;
        let count = |sections: &[std::sync::Arc<Section>]| -> usize {
            sections.iter().map(|section| section.hunks.len()).sum()
        };
        let before = count(&self.sections[..index]);
        Some((before + at + 1, count(&self.sections)))
    }

    /// The lines of hunk `hunk` of the file at `path`, as [`Rows::hunk_at`] counts them: from
    /// its header to its last line, card or filler row. O(1) for the file, then O(log hunks).
    pub(crate) fn hunk_lines(&self, path: &[u8], hunk: usize) -> Option<Range<usize>> {
        let index = self.section_of(path)?;
        let hunks = &self.sections[index].hunks;
        let hunk = u32::try_from(hunk).ok()?;
        let at = hunks.partition_point(|(at, _)| *at < hunk);
        let (found, lines) = hunks.get(at)?;
        let start = self.starts[index];
        (*found == hunk).then(|| start + lines.start as usize..start + lines.end as usize)
    }
}
