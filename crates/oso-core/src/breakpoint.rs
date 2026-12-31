//! The lines a buffer's breakpoints are on, and where a line of one text is in another that edits
//! made of it (ADR 0371): for a breakpoint as the text is edited, and between the text a program
//! was built from and the text now, both ways (`built`).
//!
//! Must not depend on: `buffer`, `editor` or `window`; it sees only texts and splices.
//!
//! - A line is known by its first character that is no blank, or by its end if it has none. Text put
//!   in just before that goes before the line, so the line moves down with a line break; text put in
//!   after it leaves the line where it is.
//! - A line that some text of outlives an edit is where that text is. One replaced whole goes to the
//!   nearest line of the new text that reads the same, blanks around it aside, as a file read again
//!   is one edit from the first change to the last. If none does, it goes as far into the new
//!   text, at most to its last line, and one deleted to the line that stands there now.
//! - A breakpoint takes the best guess, and [`LineAt::there`] says whether it is one.
//! - Reading lines has a limit, shared by all the lines of one question. Past it a line that has to
//!   be looked for is not known.
//! - Two breakpoints that come to one line become one. It has the condition, or none, of the one whose line that
//!   is, and of two such of the first.
//! - One that came with a text whose edits are not known, and whose line is not found there, is lost: it stays
//!   at its number with the mark of its line (`kept`), so that the line is found if it comes back.
//! - Nothing here panics: a row past the text is taken to its last line.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use crate::rope::Rope;
use crate::syntax::{Splice, compose};

mod built;
mod condition;
mod kept;
#[cfg(test)]
mod tests;

pub(crate) use built::Built;
pub use built::Unplaced;
pub use condition::Condition;
pub use kept::KeptLine;
pub(crate) use kept::find;

/// The most breakpoints of a buffer.
pub(crate) const MAX_BREAKPOINTS: usize = 1000;
/// How many lines away, each way, a replaced line is looked for.
const NEAR: usize = 200;
/// How many lines are read for all the lines one question looks for. A long one counts as one more
/// for each [`SHORT`] bytes.
const LINES_READ: usize = 10_000;
/// The bytes of a line that count as no more than one.
const SHORT: usize = 64;
/// The longest line that is compared, in bytes.
const LONGEST: usize = 1024;
/// The most splices a trail holds before it becomes one that covers them.
const MAX_SPLICES: usize = 4096;

/// Where a line is in another text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineAt {
    /// Its row, from 0.
    pub row: usize,
    /// Whether that is known to be the line, as it was or edited in place. If not, the line was
    /// deleted or replaced, is not in the other text yet, or could be one of several, and `row` is
    /// a guess.
    pub there: bool,
}

/// The rows of a buffer's breakpoints, from 0, in order, each once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Breakpoints {
    rows: Vec<usize>,
    /// Those of them whose line is not the one they were set on, each with that one's mark.
    lost: Vec<Lost>,
    /// The conditions of those that have one, in the order of their rows.
    conditions: Vec<(usize, Condition)>,
}

/// The row of a breakpoint that is on another line than the one it was set on, and that one's mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lost {
    row: usize,
    mark: Option<u32>,
}

/// A breakpoint as it comes to a row: whether that is its line, and its condition.
type Came = (usize, bool, Option<Condition>);

impl Breakpoints {
    pub(crate) fn rows(&self) -> &[usize] {
        &self.rows
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Sets one on `row`, or takes away the one there. Returns whether one is there now, or `None`
    /// if there is no room for one more.
    pub(crate) fn toggle(&mut self, row: usize) -> Option<bool> {
        match self.rows.binary_search(&row) {
            Ok(index) => {
                self.rows.remove(index);
                self.lost.retain(|lost| lost.row != row);
                self.conditions.retain(|(of, _)| *of != row);
                Some(false)
            }
            Err(index) if self.rows.len() < MAX_BREAKPOINTS => {
                self.rows.insert(index, row);
                Some(true)
            }
            Err(_) => None,
        }
    }

    /// The conditions, each with the row of its breakpoint, in order.
    pub(crate) fn conditions(&self) -> &[(usize, Condition)] {
        &self.conditions
    }

    /// The condition of the one on `row`, if it has one.
    pub(crate) fn condition(&self, row: usize) -> Option<&Condition> {
        let at = self.conditions.binary_search_by_key(&row, |(of, _)| *of);
        Some(&self.conditions.get(at.ok()?)?.1)
    }

    /// Gives the one on `row` `condition` in place of any it has, or none. Nothing happens if none is there.
    pub(crate) fn set_condition(&mut self, row: usize, condition: Option<Condition>) {
        if self.rows.binary_search(&row).is_err() {
            return;
        }
        let at = self.conditions.partition_point(|(of, _)| *of < row);
        let there = self.conditions.get(at).is_some_and(|(of, _)| *of == row);
        let new = condition.map(|condition| (row, condition));
        self.conditions.splice(at..at + usize::from(there), new);
    }

    /// Follows an edit that made `new` of `old`. O(breakpoints × log text), and at most
    /// [`LINES_READ`] lines more where text with breakpoints was replaced.
    pub(crate) fn follow(&mut self, trail: &Trail, old: &Rope, new: &Rope) {
        if self.rows.is_empty() {
            return;
        }
        let mut through = Through::new(&trail.splices, old, new);
        let mut lost = std::mem::take(&mut self.lost).into_iter().peekable();
        let mut sure = Vec::new();
        let looks = lost.peek().is_some();
        let conditioned = !self.conditions.is_empty();
        let mut conditions = std::mem::take(&mut self.conditions).into_iter().peekable();
        let mut came: Vec<Came> = Vec::new();
        for row in &mut self.rows {
            let LineAt { row: now, there } = through.line(*row);
            let is_lost = lost.next_if(|lost| lost.row == *row);
            if let Some(one) = is_lost {
                self.lost.push(Lost { row: now, ..one });
            } else if looks {
                sure.push(now);
            }
            if conditioned {
                let condition = conditions.next_if(|(of, _)| of == row);
                let its = condition.map(|(_, condition)| condition);
                came.push((now, there && is_lost.is_none(), its));
            }
            *row = now;
        }
        self.tidy(sure);
        self.conditions = conditions_of(came);
    }

    /// Whether the one on `row` is on a line that is not the one it was set on.
    pub(crate) fn is_lost(&self, row: usize) -> bool {
        self.lost
            .binary_search_by_key(&row, |lost| lost.row)
            .is_ok()
    }

    /// Each as it is kept while its text, `text`, is not there.
    pub(crate) fn kept(&self, text: &Rope) -> Vec<KeptLine> {
        let mut lost = self.lost.iter().peekable();
        (self.rows.iter())
            .map(|row| {
                let lost = lost.next_if(|lost| lost.row == *row);
                KeptLine {
                    row: *row,
                    mark: lost.map_or_else(|| kept::mark(text, *row), |lost| lost.mark),
                    condition: self.condition(*row).cloned(),
                }
            })
            .collect()
    }

    /// Puts `lines` in place of any there, each where it is found in `text`, or lost at its number.
    pub(crate) fn find(&mut self, lines: &[KeptLine], text: &Rope) {
        let found = kept::find(text, lines);
        self.rows = found.iter().map(|at| at.row).collect();
        let sure = (found.iter().filter(|at| at.there).map(|at| at.row)).collect();
        self.lost = (found.iter().zip(lines))
            .filter(|(at, _)| !at.there)
            .map(|(at, line)| Lost {
                row: at.row,
                mark: line.mark,
            })
            .collect();
        self.tidy(sure);
        let came =
            (found.iter().zip(lines)).map(|(at, line)| (at.row, at.there, line.condition.clone()));
        self.conditions = conditions_of(came.collect());
    }

    /// Puts them in order, each row once. One that is among the rows `sure`, of those not lost, is not lost.
    fn tidy(&mut self, mut sure: Vec<usize>) {
        // In order most of the time, when this allocates nothing.
        if !self.rows.is_sorted() {
            self.rows.sort_unstable();
        }
        self.rows.dedup();
        if !self.lost.is_empty() {
            sure.sort_unstable();
            self.lost
                .retain(|lost| sure.binary_search(&lost.row).is_err());
            self.lost.sort_by_key(|lost| lost.row);
            self.lost.dedup_by_key(|lost| lost.row);
        }
    }
}

/// The conditions of the breakpoints that `came` to their rows, by the module's rule for two on one.
fn conditions_of(mut came: Vec<Came>) -> Vec<(usize, Condition)> {
    came.sort_by_key(|(row, sure, _)| (*row, !sure));
    came.dedup_by_key(|(row, ..)| *row);
    (came.into_iter())
        .filter_map(|(row, _, condition)| Some((row, condition?)))
        .collect()
}

/// What edits did to a text, as one batch, however many they were.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Trail {
    splices: Vec<Splice>,
    /// The lengths of the text before all of them and after.
    old_len: usize,
    new_len: usize,
    /// Whether the splices are the edits, not one that covers them.
    exact: bool,
}

impl Trail {
    /// No edit yet, of a text of `len` bytes.
    pub(crate) fn new(len: usize) -> Self {
        Self {
            splices: Vec::new(),
            old_len: len,
            new_len: len,
            exact: true,
        }
    }

    /// Everything replaced, for a change whose edits are not known.
    pub(crate) fn whole(old_len: usize, new_len: usize) -> Self {
        Self {
            splices: vec![Splice {
                start: 0,
                old_len,
                new_len,
            }],
            old_len,
            new_len,
            exact: false,
        }
    }

    /// How many splices it holds, which each batch more is composed with.
    pub(crate) fn len(&self) -> usize {
        self.splices.len()
    }

    /// Takes in one more batch, whose offsets are in the text that the edits so far made.
    pub(crate) fn push(&mut self, batch: &[Splice]) {
        for splice in batch {
            let without = self.new_len.saturating_sub(splice.old_len);
            self.new_len = without.saturating_add(splice.new_len);
        }
        match compose(&self.splices, batch) {
            Some(all) if all.len() <= MAX_SPLICES => self.splices = all,
            Some(all) => {
                self.splices = covering(&all).into_iter().collect();
                self.exact = false;
            }
            None => *self = Self::whole(self.old_len, self.new_len),
        }
    }
}

/// One splice from the start of the first of `splices` to the end of the last.
fn covering(splices: &[Splice]) -> Option<Splice> {
    let (first, last) = (splices.first()?, splices.last()?);
    let old_len = (last.start + last.old_len).saturating_sub(first.start);
    let shift: isize = splices.iter().map(grown).sum();
    Some(Splice {
        start: first.start,
        old_len,
        new_len: old_len.saturating_add_signed(shift),
    })
}

/// How much longer `splice` makes the text.
fn grown(splice: &Splice) -> isize {
    splice.new_len as isize - splice.old_len as isize
}

/// The way of lines from one text to another.
struct Through<'a> {
    splices: &'a [Splice],
    /// How much longer the text is before each splice.
    shifts: Vec<isize>,
    old: &'a Rope,
    new: &'a Rope,
    /// How many lines may still be read.
    left: usize,
    /// The lines of the new text that were read, and the rows of each by how it reads.
    read: Range<usize>,
    rows: HashMap<String, BTreeSet<usize>>,
}

impl<'a> Through<'a> {
    fn new(splices: &'a [Splice], old: &'a Rope, new: &'a Rope) -> Self {
        let mut shift = 0;
        let shifts = (splices.iter())
            .map(|splice| {
                let before = shift;
                shift += grown(splice);
                before
            })
            .collect();
        Self {
            splices,
            shifts,
            old,
            new,
            left: LINES_READ,
            read: 0..0,
            rows: HashMap::new(),
        }
    }

    /// Where the line `row` of the old text is in the new, by the module's rules.
    fn line(&mut self, row: usize) -> LineAt {
        let row = row.min(self.old.line_count().saturating_sub(1));
        let there = |row| LineAt { row, there: true };
        let known = known_by(self.old, row);
        let after = (self.splices).partition_point(|splice| splice.start <= known);
        let Some(index) = after.checked_sub(1) else {
            return there(row);
        };
        let (splice, shift) = (self.splices[index], self.shifts[index]);
        let old_end = splice.start.saturating_add(splice.old_len);
        if known >= old_end {
            let offset = known.saturating_add_signed(shift + grown(&splice));
            return there(row_of(self.new, offset));
        }
        let start = splice.start.saturating_add_signed(shift);
        let end = start.saturating_add(splice.new_len);
        let line_end = self.old.line_end(row);
        if old_end < line_end {
            return there(row_of(self.new, end));
        }
        let first = row_of(self.new, start);
        let end = self.new.offset_to_point(end);
        // A new text that ends with a line break has its last line before it.
        let last = if end.row > first && end.column == 0 {
            end.row - 1
        } else {
            end.row
        };
        let into = row - row_of(self.old, splice.start);
        let nearest = first + into.min(last - first);
        if let Some(found) = self.same(row, (first, last), nearest) {
            return found;
        }
        LineAt {
            row: nearest,
            // Edited in place: its line break is still there, with one line before it.
            there: old_end == line_end && first == last,
        }
    }

    /// The line of the new text from `first` to `last`, the nearest to `nearest`, that reads as the
    /// old text's `row` does; known to be it if no other near does. The one below goes first of two
    /// as near.
    fn same(
        &mut self,
        row: usize,
        (first, last): (usize, usize),
        nearest: usize,
    ) -> Option<LineAt> {
        if self.left == 0 {
            return None;
        }
        let wanted = read(self.old, row).filter(|line| !line.is_empty())?;
        let window = first.max(nearest.saturating_sub(NEAR))..(nearest + NEAR).min(last) + 1;
        if !self.read_all(&window) {
            return None;
        }
        let rows = self.rows.get(&wanted)?;
        let below = rows.range(nearest..window.end).next();
        let above = rows.range(window.start..nearest).next_back();
        let row = match (below, above) {
            (Some(below), Some(above)) if nearest - above < below - nearest => *above,
            (Some(row), _) | (None, Some(row)) => *row,
            (None, None) => return None,
        };
        let there = rows.range(window).nth(1).is_none();
        Some(LineAt { row, there })
    }

    /// Reads the lines `window` of the new text, but for those already read. Returns whether the
    /// limit let it; once it did not, no more are read.
    fn read_all(&mut self, window: &Range<usize>) -> bool {
        if window.start > self.read.end || window.end < self.read.start {
            // Apart from those read, which rows in order do not come back to.
            self.rows.clear();
            self.read = window.start..window.start;
        }
        let (before, after) = (window.start..self.read.start, self.read.end..window.end);
        if self.read_rows(before) && self.read_rows(after) {
            self.read = self.read.start.min(window.start)..self.read.end.max(window.end);
            return true;
        }
        self.left = 0;
        self.rows.clear();
        self.read = 0..0;
        false
    }

    /// Reads the lines `rows` of the new text in one go, past any too long to compare. Returns
    /// whether the limit let it.
    fn read_rows(&mut self, rows: Range<usize>) -> bool {
        let new = self.new;
        let mut row = rows.start;
        let mut line = String::new();
        'from: while row < rows.end {
            line.clear();
            for chunk in new.chunks_in_range(new.line_start(row)..new.line_end(rows.end - 1)) {
                for part in chunk.split_inclusive('\n') {
                    if line.len() + part.len() > LONGEST + 1 {
                        if !self.take(None, row) {
                            return false;
                        }
                        row += 1;
                        continue 'from;
                    }
                    line.push_str(part);
                    if part.ends_with('\n') {
                        if !self.take(Some(&line), row) {
                            return false;
                        }
                        row += 1;
                        line.clear();
                    }
                }
            }
            if !self.take(Some(&line), row) {
                return false;
            }
            row += 1;
        }
        true
    }

    /// Takes in the line `row`, `None` if it is too long to compare, unless it is past the limit.
    fn take(&mut self, line: Option<&str>, row: usize) -> bool {
        let cost = 1 + line.map_or(LONGEST, str::len) / SHORT;
        let Some(left) = self.left.checked_sub(cost) else {
            return false;
        };
        self.left = left;
        let line = line.map(|line| line.strip_suffix('\n').unwrap_or(line));
        if let Some(line) = line.filter(|line| line.len() <= LONGEST) {
            match self.rows.get_mut(line.trim()) {
                Some(rows) => drop(rows.insert(row)),
                None => drop(
                    self.rows
                        .insert(line.trim().to_owned(), BTreeSet::from([row])),
                ),
            }
        }
        true
    }
}

fn row_of(text: &Rope, offset: usize) -> usize {
    text.offset_to_point(offset).row
}

/// The offset of the character that the line `row` is known by: its first that is no blank, or its
/// end.
fn known_by(text: &Rope, row: usize) -> usize {
    let (start, end) = (text.line_start(row), text.line_end(row));
    let mut offset = start;
    for chunk in text.chunks_in_range(start..end) {
        match chunk.bytes().position(|byte| !matches!(byte, b' ' | b'\t')) {
            Some(index) => return offset + index,
            None => offset += chunk.len(),
        }
    }
    end
}

/// The line `row` without the blanks around it, unless it is too long to compare.
fn read(text: &Rope, row: usize) -> Option<String> {
    if text.line_len(row) > LONGEST {
        return None;
    }
    let line: String = (text.chunks_in_range(text.line_start(row)..text.line_end(row))).collect();
    Some(line.trim().to_owned())
}
