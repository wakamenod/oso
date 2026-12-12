//! What windows show of a status's hunks (ADR 0127, step 1d): the hunks with lines on screen,
//! each side's lines shown, those that came on screen last first.
//!
//! Must not depend on: `app`, `dispatch`, git's runner or the file system; this reads the rows
//! of the text laid out.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;

use super::{Colours, HunkId, HunkState, MAX_SHOWN_LINES, OnScreen};
use crate::vcs::layout::{Row, Section};

impl Colours {
    /// What windows show of the text of `generation`: its hunks with lines on screen, those
    /// that came on screen last first. A look at another text is dropped.
    pub(super) fn show(&mut self, generation: u64, lines: &[Range<usize>]) {
        let Some(built) = self.built.clone().filter(|_| generation == self.generation) else {
            return;
        };
        // Each hunk's first and last line shown, in the order they show.
        let mut found: Vec<((Section, usize, usize), usize, usize)> = Vec::new();
        for range in lines {
            // A window at the text's end shows the empty line after its last break.
            let len = built.rows.len();
            let rows = &built.rows[range.start.min(len)..range.end.min(len)];
            for row in rows.iter().take(MAX_SHOWN_LINES) {
                let Row::Line {
                    section,
                    file,
                    hunk,
                    line,
                } = *row
                else {
                    continue;
                };
                let at = (section, file, hunk);
                match found.iter_mut().find(|(of, ..)| *of == at) {
                    Some((_, first, last)) => {
                        *first = (*first).min(line);
                        *last = (*last).max(line);
                    }
                    None => found.push((at, line, line)),
                }
            }
        }
        self.clock += 1;
        let before: HashSet<HunkId> = self.screen.iter().map(|on| on.id).collect();
        let mut screen = Vec::new();
        for ((section, file, hunk), first, last) in found {
            let (Some(shown), Some(patch)) = (
                built.file(section, file),
                built.patches.get(&(section, file)),
            ) else {
                continue;
            };
            let (Some(id), Some(lines)) = (
                self.id(shown, patch, hunk),
                patch.hunks.get(hunk).map(|hunk| &hunk.lines),
            ) else {
                continue;
            };
            let sides = shown_sides(lines, first, last);
            let state = self.hunks.entry(id).or_insert_with(|| HunkState {
                patch: Arc::clone(patch),
                hunk,
                sides: Default::default(),
                seen: 0,
            });
            if !state.is(patch, hunk) {
                continue;
            }
            if !before.contains(&id) {
                state.seen = self.clock;
            }
            if screen.iter().all(|on: &OnScreen| on.id != id) {
                screen.push(OnScreen { id, sides });
            }
        }
        // The newest on screen first, else in the screen's order.
        let seen = |on: &OnScreen| self.hunks.get(&on.id).map_or(0, |state| state.seen);
        screen.sort_by_key(|on| std::cmp::Reverse(seen(on)));
        self.screen = screen;
    }
}

/// The run of each side's lines, old then new, from 1, that `lines`, a hunk's, shows from its
/// `first` to its `last`: a context line is a line of both sides.
fn shown_sides(lines: &[Vec<u8>], first: usize, last: usize) -> [Option<(u32, u32)>; 2] {
    let mut sides: [Option<(u32, u32)>; 2] = [None, None];
    let mut numbers = [0u32; 2];
    for (at, line) in lines.iter().enumerate().take(last.saturating_add(1)) {
        let of: &[usize] = match line.first() {
            Some(b' ') => &[0, 1],
            Some(b'-') => &[0],
            Some(b'+') => &[1],
            _ => &[],
        };
        for &side in of {
            numbers[side] = numbers[side].saturating_add(1);
            if at >= first {
                let number = numbers[side];
                let span = &mut sides[side];
                *span = Some(span.map_or((number, number), |(from, _)| (from, number)));
            }
        }
    }
    sides
}
