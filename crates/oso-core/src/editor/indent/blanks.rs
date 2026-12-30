//! Squeezing blanks at every cursor, as Emacs does (ADR 0115): `cycle-spacing` (`M-SPC`),
//! `just-one-space`, `delete-horizontal-space` (`M-\`) and `delete-blank-lines` (`C-x C-o`).
//!
//! Must not depend on: `command` or `keymap`; the commands call this, and say whether
//! `cycle-spacing` just ran.
//!
//! - Blanks are spaces and tabs, as for `delete-indentation`: a full-width space is text, and a
//!   blank a combining mark is on stays as the mark's base.
//! - Folded text is a wall: a run of blanks ends at a fold's edge.
//! - Cursors in one run of blanks count once. One command is one edit.
//! - What one command reads is at most [`READ`] bytes; past it, it changes nothing.

use std::ops::Range;

use super::{IndentError, text_of};
use crate::buffer::{Buffer, BufferId, EditError, Replacement};
use crate::display_map::DisplaySnapshot;
use crate::display_map::cell::is_mark;
use crate::editor::Editor;
use crate::rope::Rope;
use crate::selection::{MarkActive, SelectionSet};
use crate::sum_tree::Bias;
use crate::window::WindowId;

/// The most bytes one command reads to find its blanks, as `M-^` over a region may.
const READ: usize = super::line::JOIN_READ;

/// How much of the text next to a cursor is read first: most runs of blanks are short.
const FIRST_READ: usize = 64;

/// Where a `cycle-spacing` stands: what its last key left, so that the next goes on only from
/// there, and what its first key found.
#[derive(Clone, Debug)]
pub(in crate::editor) struct SpacingCycle {
    window: WindowId,
    buffer: BufferId,
    revision: u64,
    cursors: Vec<usize>,
    /// The runs of blanks as they are now.
    runs: Vec<Range<usize>>,
    /// The runs as the first key found them: blanks only.
    found: Vec<String>,
    /// The cursors as the first key found them.
    before: SelectionSet,
    /// The second key took the blanks away, so the next puts them back.
    removed: bool,
}

impl Editor {
    /// `M-SPC` (`cycle-spacing`): makes the blanks around each cursor one space, or as many as
    /// `count` says ([`Editor::just_one_space`]). With `repeated` and no count, right after
    /// itself: takes them all away, then puts back the text and the cursors as they were, then
    /// starts again. A text, a cursor or a window that changed meanwhile starts it again too.
    ///
    /// # Errors
    ///
    /// Nothing changes: those of [`Editor::just_one_space`].
    pub fn cycle_spacing(
        &mut self,
        count: Option<isize>,
        repeated: bool,
        max_bytes: usize,
    ) -> Result<(), IndentError> {
        let last = self.key_runs.spacing.take();
        let going = last.filter(|cycle| repeated && count.is_none() && self.stands_at(cycle));
        let cycle = match going {
            None => {
                let before = self.window().selections.clone();
                let (runs, found) = self.squeeze(count.unwrap_or(1), max_bytes)?;
                (runs, found, before, false)
            }
            Some(cycle) if !cycle.removed => {
                let none = vec![String::new(); cycle.runs.len()];
                let runs = self.put(&cycle.runs, &none)?;
                (runs, cycle.found, cycle.before, true)
            }
            Some(cycle) => {
                self.put(&cycle.runs, &cycle.found)?;
                let selections = &mut self.windows[self.selected].selections;
                *selections = cycle.before;
                selections.set_mark_active(MarkActive::Inactive);
                return Ok(());
            }
        };
        let (runs, found, before, removed) = cycle;
        let (window, buffer) = self.current();
        self.key_runs.spacing = Some(SpacingCycle {
            window: window.id(),
            buffer: window.buffer(),
            revision: buffer.revision(),
            cursors: cursors(&window.selections),
            runs,
            found,
            before,
            removed,
        });
        Ok(())
    }

    /// `just-one-space`: makes the blanks around each cursor `count` spaces, with the cursor
    /// after them. A negative `count` takes the line breaks among them too, and leaves as many
    /// spaces as it says without its sign.
    ///
    /// # Errors
    ///
    /// Nothing changes: a read-only buffer, more blanks than one command reads, or more than
    /// `max_bytes` to insert.
    pub fn just_one_space(&mut self, count: isize, max_bytes: usize) -> Result<(), IndentError> {
        self.squeeze(count, max_bytes).map(|_| ())
    }

    /// `M-\` (`delete-horizontal-space`): deletes the blanks around each cursor, or with
    /// `before_only` those before it.
    ///
    /// # Errors
    ///
    /// Nothing changes: a read-only buffer, or more blanks than one command reads.
    pub fn delete_horizontal_space(&mut self, before_only: bool) -> Result<(), IndentError> {
        let side = if before_only {
            Side::Before
        } else {
            Side::Both
        };
        let runs = runs_at_cursors(self.editable()?, &self.window().selections, side, false)?;
        self.put(&runs, &vec![String::new(); runs.len()])?;
        Ok(())
    }

    /// `C-x C-o` (`delete-blank-lines`): at each cursor on one of several blank lines, leaves
    /// that one; on a lone blank line, deletes it; on another line, deletes the blank lines
    /// after it. At the buffer's end it leaves no blank line, as Emacs. A line of blanks only
    /// is blank. Where several cursors are at one run of blank lines, the first decides.
    ///
    /// # Errors
    ///
    /// Nothing changes: a read-only buffer, or more blanks than one command reads.
    pub fn delete_blank_lines(&mut self) -> Result<(), IndentError> {
        let buffer = self.editable()?;
        let set = &self.window().selections;
        let mut budget = READ;
        let mut deleted = Vec::new();
        let mut targets = Vec::with_capacity(set.len());
        let mut last: Option<BlankLines> = None;
        for at in set.iter().map(|selection| selection.cursor) {
            if let Some(lines) = last.as_ref().filter(|lines| lines.holds(at, buffer.text())) {
                targets.push(lines.target);
                continue;
            }
            let passed = last.as_ref().map(|lines| lines.range.start);
            let found = blank_lines(buffer, at, passed, &mut budget)?;
            targets.push(found.as_ref().and_then(|lines| lines.target));
            if let Some(lines) = found {
                deleted.extend(lines.deleted.iter().filter(|r| !r.is_empty()).cloned());
                last = Some(lines);
            }
        }
        let texts = vec![String::new(); deleted.len()];
        self.put_from(&deleted, &texts, targets)?;
        Ok(())
    }

    /// The selected window's buffer, if it can be edited.
    fn editable(&self) -> Result<&Buffer, EditError> {
        let (_, buffer) = self.current();
        match buffer.read_only() {
            Some(reason) => Err(EditError::ReadOnly(reason)),
            None => Ok(buffer),
        }
    }

    /// Whether the selected window, its text and its cursors are as `cycle` left them.
    fn stands_at(&self, cycle: &SpacingCycle) -> bool {
        let (window, buffer) = self.current();
        cycle.window == window.id()
            && cycle.buffer == window.buffer()
            && cycle.revision == buffer.revision()
            && cycle.cursors == cursors(&window.selections)
    }

    /// Makes the blanks around each cursor as many spaces as `count` says. Returns the runs as
    /// they are then, and the blanks each held.
    fn squeeze(
        &mut self,
        count: isize,
        max_bytes: usize,
    ) -> Result<(Vec<Range<usize>>, Vec<String>), IndentError> {
        let buffer = self.editable()?;
        let set = &self.window().selections;
        let runs = runs_at_cursors(buffer, set, Side::Both, count < 0)?;
        let spaces = count.unsigned_abs();
        if spaces
            .checked_mul(runs.len())
            .is_none_or(|bytes| bytes > max_bytes)
        {
            return Err(IndentError::TooMuchText);
        }
        let rope = buffer.text();
        let found = runs.iter().map(|run| text_of(rope, run.clone())).collect();
        let runs = self.put(&runs, &vec![" ".repeat(spaces); runs.len()])?;
        Ok((runs, found))
    }

    /// Puts each of `texts` in place of its range of `runs`, and each cursor in one of them
    /// after its text. Returns the runs as they are then.
    fn put(
        &mut self,
        runs: &[Range<usize>],
        texts: &[String],
    ) -> Result<Vec<Range<usize>>, IndentError> {
        let targets = (self.window().selections.iter())
            .map(|selection| {
                let run = runs.get(runs.partition_point(|run| run.end < selection.cursor))?;
                (run.start <= selection.cursor).then_some(run.end)
            })
            .collect();
        self.put_from(runs, texts, targets)
    }

    /// Puts each of `texts` in place of its range of `runs`, in order and apart, as one edit,
    /// the cursors moved to their `targets` first, so that each follows the edit from there. A
    /// range that holds its text already is not touched. Returns the ranges of the texts.
    fn put_from(
        &mut self,
        runs: &[Range<usize>],
        texts: &[String],
        targets: Vec<Option<usize>>,
    ) -> Result<Vec<Range<usize>>, IndentError> {
        let (window, buffer) = self.current();
        let (id, rope) = (window.buffer(), buffer.text());
        let before = window.selections.clone();
        let mut edits = Vec::with_capacity(runs.len());
        let mut placed = Vec::with_capacity(runs.len());
        let (mut added, mut removed) = (0, 0);
        for (run, text) in runs.iter().zip(texts) {
            let start = run.start + added - removed;
            placed.push(start..start + text.len());
            added += text.len();
            removed += run.len();
            if run.len() != text.len() || text_of(rope, run.clone()) != *text {
                edits.push(Replacement {
                    range: run.clone(),
                    text,
                });
            }
        }
        let mut targets = targets.into_iter();
        let selections = &mut self.windows[self.selected].selections;
        selections.update(|selection| {
            if let Some(Some(at)) = targets.next() {
                selection.move_to(at);
            }
            Ok::<(), ()>(())
        });
        if let Err(error) = self.apply_edits(id, &edits) {
            self.windows[self.selected].selections = before;
            return Err(error.into());
        }
        Ok(placed)
    }
}

/// The offsets of the cursors of `set`.
fn cursors(set: &SelectionSet) -> Vec<usize> {
    set.iter().map(|selection| selection.cursor).collect()
}

/// Which blanks next to a cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Before,
    Both,
}

/// The run of blanks at each cursor of `set`, in order and apart, with line breaks among them
/// if `breaks`; empty where there is none.
fn runs_at_cursors(
    buffer: &Buffer,
    set: &SelectionSet,
    side: Side,
    breaks: bool,
) -> Result<Vec<Range<usize>>, IndentError> {
    let (rope, display) = (buffer.text(), buffer.display());
    let mut budget = READ;
    let mut runs: Vec<Range<usize>> = Vec::with_capacity(set.len());
    for at in set.iter().map(|selection| selection.cursor) {
        let last = runs.last().map(|run| run.end);
        if side == Side::Both && last.is_some_and(|end| at <= end) {
            continue;
        }
        let start = blanks_back(rope, at, breaks, &mut budget)?;
        let end = match side {
            Side::Before => at,
            Side::Both => blanks_on(rope, at, breaks, &mut budget)?,
        };
        let run = shown(&display, at, start..end);
        match runs.last_mut() {
            // A later cursor's blanks before it go on from an earlier one's.
            Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
            _ => runs.push(run),
        }
    }
    Ok(runs)
}

/// What `delete-blank-lines` does at a run of blank lines.
struct BlankLines {
    /// The run, from its first line's start to past its last.
    range: Range<usize>,
    /// What goes of it, in order.
    deleted: [Range<usize>; 2],
    /// Where a cursor in it goes, before the deletion; `None` where the deletion moves it.
    target: Option<usize>,
}

impl BlankLines {
    /// Whether `at` is on one of its lines, in `rope`.
    fn holds(&self, at: usize, rope: &Rope) -> bool {
        self.range.start <= at && (at < self.range.end || self.range.end == rope.len())
    }
}

/// The blank lines a cursor at `at` works on: those around it if its line is blank, or those
/// after its line. `None` if there are none, or if they are those that start at `passed`, which
/// an earlier cursor on the same line took.
fn blank_lines(
    buffer: &Buffer,
    at: usize,
    passed: Option<usize>,
    budget: &mut usize,
) -> Result<Option<BlankLines>, IndentError> {
    let (rope, display) = (buffer.text(), buffer.display());
    let row = rope.offset_to_point(at).row;
    let (start, end) = (rope.line_start(row), rope.line_end(row));
    let next = rope.line_start(row + 1);
    // Past the last whole line in blanks that end at `to`.
    let whole = |from: usize, to: usize| {
        if to == rope.len() {
            return to;
        }
        let breaks = text_of(rope, from..to);
        breaks.rfind('\n').map_or(from, |last| from + last + 1)
    };
    let on = blanks_on(rope, start, true, budget)?;
    if on < end {
        if next <= end || passed == Some(next) {
            return Ok(None);
        }
        let blanks = shown(&display, end, end..blanks_on(rope, end, true, budget)?);
        let past = whole(end, blanks.end);
        return Ok((past > next).then_some(BlankLines {
            range: next..past,
            deleted: [next..past, past..past],
            target: None,
        }));
    }
    let back = blanks_back(rope, start, true, budget)?;
    let blanks = shown(&display, at, back..on);
    // The first line's start: past the end of the text line before, if there is one.
    let first = if blanks.start == 0 {
        0
    } else {
        let before = text_of(rope, blanks.start..start.max(blanks.start));
        before
            .find('\n')
            .map_or(start, |line| blanks.start + line + 1)
    };
    let past = whole(start, blanks.end).max(start);
    let kept = next.min(past);
    let (deleted, target) = if past == rope.len() && next > end {
        // Blank lines to the buffer's end, from one with a line break: Emacs keeps none.
        ([first..past, past..past], first)
    } else if first == start && past == kept {
        ([start..past, past..past], start)
    } else {
        ([first..start, kept..past], start)
    };
    Ok(Some(BlankLines {
        range: first..past,
        deleted,
        target: Some(target),
    }))
}

/// `blanks`, a run around `at`, up to the folds nearest to `at` on each side; empty for a
/// cursor inside a fold.
fn shown(display: &DisplaySnapshot, at: usize, blanks: Range<usize>) -> Range<usize> {
    let mut run = blanks.clone();
    if blanks.is_empty() {
        return run;
    }
    for fold in display.folds_in(blanks) {
        if fold.range.end <= at {
            run.start = run.start.max(fold.range.end);
        } else if fold.range.start >= at {
            run.end = run.end.min(fold.range.start);
            break;
        } else {
            return at..at;
        }
    }
    run
}

/// Where the blanks just before `at` start, with line breaks among them if `breaks`.
fn blanks_back(
    rope: &Rope,
    at: usize,
    breaks: bool,
    budget: &mut usize,
) -> Result<usize, IndentError> {
    let mut size = FIRST_READ;
    loop {
        let from = rope.clip_offset(at.saturating_sub(size), Bias::Left);
        let text = read(rope, from..at, budget)?;
        let bytes = text.as_bytes();
        let blanks = (0..bytes.len())
            .rev()
            .take_while(|&index| is_blank(bytes, index, breaks))
            .count();
        if blanks < bytes.len() || from == 0 {
            return Ok(at - blanks);
        }
        size = size.saturating_mul(8);
    }
}

/// Where the blanks just after `at` end, with line breaks among them if `breaks`. A blank a
/// combining mark is on is the mark's base, not a blank.
fn blanks_on(
    rope: &Rope,
    at: usize,
    breaks: bool,
    budget: &mut usize,
) -> Result<usize, IndentError> {
    let mut size = FIRST_READ;
    loop {
        // Past a whole character, so that what follows the blanks is read with them.
        let to = rope.clip_offset(at.saturating_add(size), Bias::Right);
        let text = read(rope, at..to, budget)?;
        let bytes = text.as_bytes();
        let blanks = (0..bytes.len())
            .take_while(|&index| is_blank(bytes, index, breaks))
            .count();
        // A `\r` that ends what was read may be a line break's: it is read again with more.
        if blanks + 1 < bytes.len() || to == rope.len() {
            let marked = text[blanks..].chars().next().is_some_and(is_mark);
            let base = marked && blanks > 0 && matches!(bytes[blanks - 1], b' ' | b'\t');
            return Ok(at + blanks - usize::from(base));
        }
        size = size.saturating_mul(8);
    }
}

/// The text in `range`, taken from what is left of `budget`.
fn read(rope: &Rope, range: Range<usize>, budget: &mut usize) -> Result<String, IndentError> {
    *budget = budget
        .checked_sub(range.len())
        .ok_or(IndentError::TooManyBlanks)?;
    Ok(text_of(rope, range))
}

/// Whether the byte of `text` at `index` is a space or a tab, or with `breaks` a line break's.
fn is_blank(text: &[u8], index: usize, breaks: bool) -> bool {
    match text[index] {
        b' ' | b'\t' => true,
        b'\n' => breaks,
        b'\r' => breaks && text.get(index + 1) == Some(&b'\n'),
        _ => false,
    }
}

#[cfg(test)]
mod tests;
