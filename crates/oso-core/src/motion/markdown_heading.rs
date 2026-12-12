//! Motion by Markdown's headings (ADR 0286, PR 1): `C-c C-n` and `C-c C-p` to the next and the
//! previous heading, `C-c C-f` and `C-c C-b` to the next and the previous of the same level
//! under the same parent, and `C-c C-u` up to the parent, where Org's heading motion goes
//! (ADR 0228, step 10d) with Markdown's headings in place of Org's.
//!
//! Must not depend on: `buffer`, `window` or `editor`; it reads a display snapshot only.
//!
//! - A heading is an ATX heading that starts a top-level block: at a line's start, one to six
//!   `#`, then a space or a tab. Its level is how many. A line inside fenced code is none,
//!   fences read as the level-1 headings' scale reads them ([`FenceState`]); a setext heading
//!   is none either.
//! - A fence can hold any line, so only the buffer's start tells whether a line is inside one:
//!   each cursor's motion reads the lines from there, in order, at the cost of their bytes from
//!   the command's [`WalkBudget`]. A count step that runs out leaves the cursor where the step
//!   before it left it (ADR 0190); only a buffer with more than 4 MiB before the heading wanted
//!   gets there.
//! - Markdown folds nothing, so every heading shows.

use super::{HeadingError, HeadingMotion, WalkBudget, buffer_line_start, text};
use crate::display_map::{DisplaySnapshot, FenceState};
use crate::selection::Selection;

/// The most `#` a heading starts with.
const MAX_LEVEL: usize = 6;

/// A heading: where its line starts, and its level.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Heading {
    start: usize,
    level: usize,
}

/// Moves `selection` by `n` of `motion` over Markdown's headings, as Org's heading motion moves
/// over Org's ([`super::move_by_headings`]), back for a negative `n` of
/// [`HeadingMotion::NextVisible`] and [`HeadingMotion::SameLevel`].
///
/// # Errors
///
/// What `C-c C-u` says before the first heading and on a heading of level 1, once it has moved
/// the cursor as Org's does.
pub fn move_by_markdown_headings(
    display: &DisplaySnapshot,
    selection: &mut Selection,
    motion: HeadingMotion,
    n: isize,
    budget: &mut WalkBudget,
) -> Result<(), HeadingError> {
    let from = selection.cursor;
    let mut outline = Outline::new(display, budget);
    let mut done = None;
    let (to, result) = match outline.walk(from, motion, n, &mut done) {
        Some(Ok(to)) => (Some(to), Ok(())),
        Some(Err((to, error))) => (Some(to), Err(error)),
        None => (None, Ok(())),
    };
    // Past the budget, where the last whole step left it.
    selection.move_to(to.or(done).unwrap_or(from));
    result
}

/// Whether fenced code is open once each line that starts at one of `lines`, ascending, is
/// read, fences read as the headings' are: what a line that is no fence's is inside of, for
/// Markdown's table alignment (ADR 0286, PR 2). One pass from the buffer's start; `None` if
/// `budget` ran out first.
pub(crate) fn fenced_at(
    display: &DisplaySnapshot,
    lines: &[usize],
    budget: &mut WalkBudget,
) -> Option<Vec<bool>> {
    let mut outline = Outline::new(display, budget);
    lines
        .iter()
        .map(|&line| {
            outline.read_through(line)?;
            Some(outline.fence.is_open())
        })
        .collect()
}

/// The lines of a fenced code block: where its opening fence's line starts, and where its
/// closing fence's does, `None` if the text ends first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlockLines {
    pub(crate) open: usize,
    pub(crate) close: Option<usize>,
}

/// The fenced code block that the line starting at `line` opens, is in or closes, fences read
/// as the headings' are, for `C-c '` (ADR 0286, PR 3). One pass from the buffer's start to the
/// block's end. `Some(None)` if the line is in no block; `None` if `budget` ran out first.
pub(crate) fn code_block_at(
    display: &DisplaySnapshot,
    line: usize,
    budget: &mut WalkBudget,
) -> Option<Option<BlockLines>> {
    let mut outline = Outline::new(display, budget);
    if line > 0 {
        outline.read_through(line - 1)?;
    }
    let (inside, opened) = (outline.fence.is_open(), outline.opened);
    outline.read_through(line)?;
    let open = match (inside, outline.fence.is_open()) {
        (true, _) => opened,
        (false, true) => line,
        (false, false) => return Some(None),
    };
    while outline.fence.is_open() && !outline.done() {
        outline.read(Until::Closed);
    }
    if outline.spent {
        return None;
    }
    let close = (!outline.fence.is_open()).then_some(outline.last);
    Some(Some(BlockLines { open, close }))
}

/// The headings of a buffer, read from its start as far as a motion needs them.
struct Outline<'a> {
    display: &'a DisplaySnapshot,
    budget: &'a mut WalkBudget,
    /// The headings read, in order.
    headings: Vec<Heading>,
    /// Where the next line to read starts.
    next: usize,
    fence: FenceState,
    /// Where the line that opened the open fenced code block starts.
    opened: usize,
    /// Where the last line read starts.
    last: usize,
    /// The budget ran out.
    spent: bool,
}

/// What a motion's step gives: where it goes, or `None` once the budget ran out.
type Step = Option<Result<usize, (usize, HeadingError)>>;

impl<'a> Outline<'a> {
    fn new(display: &'a DisplaySnapshot, budget: &'a mut WalkBudget) -> Self {
        Self {
            display,
            budget,
            headings: Vec::new(),
            next: 0,
            fence: FenceState::default(),
            opened: 0,
            last: 0,
            spent: false,
        }
    }

    fn done(&self) -> bool {
        self.next > self.display.len() || self.spent
    }

    /// Reads lines until the one that starts at `line` is read, or the text ends; `None` if
    /// the budget ran out first.
    fn read_through(&mut self, line: usize) -> Option<()> {
        while self.next <= line && !self.done() {
            self.read(Until::Past(line));
        }
        (!self.spent).then_some(())
    }

    /// The heading at `index`, reading on until it is read; `None` inside past the last, and
    /// `None` if the budget ran out first.
    fn heading(&mut self, index: usize) -> Option<Option<Heading>> {
        while self.headings.len() <= index && !self.done() {
            self.read(Until::Headings(index + 1));
        }
        match self.headings.get(index) {
            Some(&heading) => Some(Some(heading)),
            None if self.spent => None,
            None => Some(None),
        }
    }

    /// How many of the headings read start at or before `at`.
    fn count_through(&self, at: usize) -> usize {
        self.headings.partition_point(|heading| heading.start <= at)
    }

    /// Where `motion` takes a cursor at `from` with `n`. `done` is where the last whole count
    /// step left it.
    fn walk(
        &mut self,
        from: usize,
        motion: HeadingMotion,
        n: isize,
        done: &mut Option<usize>,
    ) -> Step {
        if !text::seek(self.budget) {
            return None;
        }
        let line = buffer_line_start(self.display, from);
        self.read_through(line)?;
        // The headings before the cursor's line, and the one it is on or under.
        let through = self.count_through(line);
        let before = self
            .headings
            .partition_point(|heading| heading.start < line);
        match motion {
            HeadingMotion::NextVisible => self.next_heading(line, through, before, n, done),
            HeadingMotion::SameLevel => self.same_level(through, n, done),
            HeadingMotion::Up => Some(self.up(line, through, n, done)),
        }
    }

    /// `C-c C-n` with `n`, `C-c C-p` with `-n`: on past the line's end, or back from its start;
    /// past the last heading to the end, before the first to the start.
    fn next_heading(
        &mut self,
        line: usize,
        through: usize,
        before: usize,
        n: isize,
        done: &mut Option<usize>,
    ) -> Step {
        let count = n.unsigned_abs();
        if n < 0 {
            if count > before {
                return Some(Ok(0));
            }
            for step in 1..count {
                *done = Some(self.headings[before - step].start);
            }
            return Some(Ok(self.headings[before - count].start));
        }
        let mut to = line;
        for step in 0..count {
            match self.heading(through + step)? {
                Some(heading) => to = heading.start,
                None => return Some(Ok(self.display.len())),
            }
            *done = Some(to);
        }
        Some(Ok(to))
    }

    /// `C-c C-f` with `n`, `C-c C-b` with `-n`: the `n`th heading of this one's level on or back
    /// from it, stopping at its parent's end; before the first heading, the first, or the
    /// start back.
    fn same_level(&mut self, through: usize, n: isize, done: &mut Option<usize>) -> Step {
        if through == 0 {
            if n < 0 {
                return Some(Ok(0));
            }
            return Some(Ok(self.heading(0)?.map_or(self.display.len(), |h| h.start)));
        }
        let current = self.headings[through - 1];
        let mut to = current.start;
        let mut left = n.unsigned_abs();
        let mut index = through - 1;
        while left > 0 {
            let found = if n < 0 {
                let Some(back) = index.checked_sub(1) else {
                    break;
                };
                index = back;
                self.headings[index]
            } else {
                index += 1;
                match self.heading(index)? {
                    Some(heading) => heading,
                    None => break,
                }
            };
            if found.level < current.level {
                break;
            }
            if found.level == current.level {
                left -= 1;
                to = found.start;
                *done = Some(to);
            }
        }
        Some(Ok(to))
    }

    /// `C-c C-u` with `n`: the heading the cursor is on or under, then the one it is under, `n`
    /// times; before the first heading, or on one of level 1, an error once the cursor went to
    /// the line's or the heading's start.
    fn up(
        &mut self,
        line: usize,
        through: usize,
        n: isize,
        done: &mut Option<usize>,
    ) -> Result<usize, (usize, HeadingError)> {
        let Some(index) = through.checked_sub(1) else {
            return Err((line, HeadingError::BeforeFirst));
        };
        let heading = self.headings[index];
        if heading.level <= 1 {
            return Err((heading.start, HeadingError::TopLevel));
        }
        let mut level = heading.level;
        let mut to = heading.start;
        *done = Some(to);
        let mut left = n;
        let mut index = index;
        while level > 1 && left > 0 && to > 0 {
            let parent = self.headings[..index]
                .iter()
                .rposition(|above| above.level < level);
            match parent {
                Some(at) => {
                    index = at;
                    to = self.headings[at].start;
                    level = self.headings[at].level;
                }
                None => {
                    to = 0;
                    level = 0;
                }
            }
            left -= 1;
            *done = Some(to);
        }
        Ok(to)
    }

    /// Reads whole lines from [`Outline::next`] until `until` holds, the text ends or the
    /// budget runs out.
    fn read(&mut self, until: Until) {
        if !text::seek(self.budget) {
            self.spent = true;
            return;
        }
        let len = self.display.len();
        let mut line = LineReader::new(self.next);
        let mut at = self.next;
        for piece in self.display.text_in(self.next..len) {
            let bytes = piece.as_bytes();
            let affordable = bytes.len().min(self.budget.left());
            let mut index = 0;
            while index < affordable {
                if line.settled {
                    match bytes[index..affordable].iter().position(|&b| b == b'\n') {
                        Some(found) => index += found,
                        None => {
                            index = affordable;
                            break;
                        }
                    }
                }
                let byte = bytes[index];
                index += 1;
                if byte != b'\n' {
                    line.read(byte);
                    continue;
                }
                self.end_line(&line);
                self.next = at + index;
                line.restart(self.next);
                if until.holds(self) {
                    self.budget.spend(index);
                    return;
                }
            }
            if affordable < bytes.len() {
                // It cannot pay for the rest of the piece: it runs out.
                self.budget.spend(bytes.len());
                self.spent = true;
                return;
            }
            self.budget.spend(index);
            at += bytes.len();
        }
        // The last line, which no break ends.
        self.end_line(&line);
        self.next = len + 1;
    }

    /// Takes in the line `line` read.
    fn end_line(&mut self, line: &LineReader) {
        let open = self.fence.is_open();
        let head = line.head();
        self.fence = self.fence.after(head, line.more);
        self.last = line.start;
        if !open && self.fence.is_open() {
            self.opened = line.start;
        }
        if open || line.lead > 0 {
            return;
        }
        let level = head.iter().take_while(|&&b| b == b'#').count();
        if (1..=MAX_LEVEL).contains(&level) && matches!(head.get(level), Some(b' ' | b'\t')) {
            self.headings.push(Heading {
                start: line.start,
                level,
            });
        }
    }
}

/// When [`Outline::read`] may stop, at a line's end.
#[derive(Clone, Copy)]
enum Until {
    /// Once the line that starts here is read.
    Past(usize),
    /// Once this many headings are read.
    Headings(usize),
    /// Once no fenced code block is open.
    Closed,
}

impl Until {
    fn holds(self, outline: &Outline<'_>) -> bool {
        match self {
            Self::Past(line) => outline.next > line,
            Self::Headings(count) => outline.headings.len() >= count,
            Self::Closed => !outline.fence.is_open(),
        }
    }
}

/// A line read byte by byte: what it holds past its leading blanks, as far as it counts.
struct LineReader {
    start: usize,
    /// Its leading spaces and tabs, while it has only those.
    lead: usize,
    /// Its bytes past them, at most [`FenceState::HEAD`].
    head: Vec<u8>,
    /// More than [`FenceState::HEAD`] bytes follow its blanks.
    more: bool,
    /// What is left of it changes nothing.
    settled: bool,
}

impl LineReader {
    fn new(start: usize) -> Self {
        Self {
            start,
            lead: 0,
            head: Vec::new(),
            more: false,
            settled: false,
        }
    }

    /// Starts reading the line that starts at `start`, keeping what `head` holds room for.
    fn restart(&mut self, start: usize) {
        self.start = start;
        self.lead = 0;
        self.head.clear();
        self.more = false;
        self.settled = false;
    }

    fn read(&mut self, byte: u8) {
        if self.head.is_empty() && matches!(byte, b' ' | b'\t') {
            self.lead += 1;
            return;
        }
        if self.head.len() < FenceState::HEAD {
            self.head.push(byte);
        } else {
            self.more = true;
        }
        self.settled = self.settles();
    }

    /// Whether the rest of the line can change nothing: past what tells a heading, past a first
    /// byte that starts neither one nor a fence, and past [`FenceState::HEAD`] bytes of a fence.
    fn settles(&self) -> bool {
        match self.head[0] {
            b'#' => self.lead > 0 || self.head.len() > MAX_LEVEL || self.head.last() != Some(&b'#'),
            b'`' | b'~' => self.more,
            _ => true,
        }
    }

    /// Its bytes past its blanks, a `\r` before its break left out.
    fn head(&self) -> &[u8] {
        match self.more {
            true => &self.head,
            false => self.head.strip_suffix(b"\r").unwrap_or(&self.head),
        }
    }
}

#[cfg(test)]
mod tests;
