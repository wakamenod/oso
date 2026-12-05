//! Commands that swap characters, words and lines, as Emacs's `transpose-chars`,
//! `transpose-words` and `transpose-lines` (ADR 0190, step 9), and the swap at every cursor
//! that `transpose-sexps` makes too.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and does not know its keys.
//!
//! - Each finds its two things as Emacs's `transpose-subr` does: the one before point, by a
//!   step back and one on, then N on from there; with 0, the one a step on from point and the
//!   one a step on from the mark. Two that overlap, or an empty one, are not two things.
//! - Each works at every cursor of the selected window (ADR 0007), within a budget they share,
//!   and the first error shows after the others have swapped. A swap that overlaps an earlier
//!   cursor's swaps nothing, so that no text is swapped twice.
//! - `transpose-lines` adds the line breaks a last line lacks, as Emacs's does.

use std::ops::Range;

use oso_core::buffer::Replacement;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::display_map::{DisplaySnapshot, TabPoint};
use oso_core::motion::{self, Edge, TOO_MUCH, WalkBudget};
use oso_core::rope::Rope;
use oso_core::selection::Selection;
use oso_core::sexp::ScanError;
use oso_core::sum_tree::Bias;
use oso_core::word;

use super::MAX_INSERT;
use super::mark::NO_MARK;

/// The transposes of characters, words and lines.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "transpose-chars",
        doc: "Swap the characters before and after every cursor, and leave point after both.\n\nWith no argument at the end of a line, swap the two characters before point. With N, drag the character before point past N characters (back if N is negative). With 0, swap the character after point with the one after the mark; point and the mark go with their characters. A character is a display cluster, a letter with its combining marks. At the buffer's edge, signal \"Beginning of buffer\" or \"End of buffer\".",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: transpose_chars,
        state: None,
    },
    Command {
        name: "transpose-words",
        doc: "Swap the word before every cursor with the one after it, and leave point after both.\n\nThe word before point is the one point is in, or else the one before it, or at the buffer's start the first. With N, drag that word past N words (back if N is negative). With 0, swap the word around or after point with the one around or after the mark; point and the mark go with their words. Words are as `forward-word` finds them. With no two words, signal \"Don't have two things to transpose\".",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: transpose_words,
        state: None,
    },
    Command {
        name: "transpose-lines",
        doc: "Swap the line of every cursor with the line above it, and leave point at the start of the line after both.\n\nOn the first line, swap it with the second. With N, drag the line above point past N lines (back if N is negative). With 0, swap the line of point with the line of the mark; point and the mark go with their lines. A last line with no line break gets one, and past the buffer's end come new empty lines, as many as it takes.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: transpose_lines,
        state: None,
    },
];

/// The signal for a command that would copy more text than one command inserts.
const TOO_MUCH_TEXT: &str = "Too much text to transpose";

/// One cursor's swap: the text from the first thing's start to the second's end, and where
/// its cursor and mark go after it. Offsets past the buffer's end are in the line breaks
/// `transpose-lines` adds there.
pub(super) struct Swap {
    range: Range<usize>,
    /// The second thing's start and the first's end, in the range.
    middle: Range<usize>,
    /// Where the cursor was before the swap.
    from: usize,
    cursor: usize,
    mark: Option<usize>,
}

impl Swap {
    /// The swap with the count `n`, which is not 0, of `first` and `second`, in the text's
    /// order, for the cursor at `from`: point goes after the thing dragged, the second's end
    /// going forward and the end of what took the first's place going back.
    pub(super) fn dragging(
        first: Range<usize>,
        second: Range<usize>,
        n: isize,
        from: usize,
    ) -> Self {
        let cursor = if n > 0 {
            second.end
        } else {
            first.start + second.len()
        };
        Self::of(first, second, from, cursor, None)
    }

    /// The swap with 0 of `first` and `second`, in the text's order, for the cursor at
    /// `from`, whose thing is the first if `cursor_first`: point and the mark each go after
    /// their thing, the first's to the second's place and back.
    pub(super) fn exchanging(
        first: Range<usize>,
        second: Range<usize>,
        cursor_first: bool,
        from: usize,
    ) -> Self {
        let (to_second, to_first) = (second.end, first.start + second.len());
        let (cursor, mark) = if cursor_first {
            (to_second, to_first)
        } else {
            (to_first, to_second)
        };
        Self::of(first, second, from, cursor, Some(mark))
    }

    fn of(
        first: Range<usize>,
        second: Range<usize>,
        from: usize,
        cursor: usize,
        mark: Option<usize>,
    ) -> Self {
        Self {
            range: first.start..second.end,
            middle: first.end..second.start,
            from,
            cursor,
            mark,
        }
    }
}

/// Makes `swaps` in the selected window's buffer and moves their cursors and marks. A swap
/// that overlaps one before it is left, so that each swaps text of its own; nothing at all
/// changes if they would copy more than [`MAX_INSERT`]. With no swap it does nothing.
pub(super) fn apply_swaps(ctx: &mut Ctx<'_>, mut swaps: Vec<Swap>) -> Result<(), CommandError> {
    swaps.sort_by_key(|swap| swap.range.start);
    let mut end = 0;
    swaps.retain(|swap| {
        let apart = swap.range.start >= end;
        if apart {
            end = swap.range.end;
        }
        apart
    });
    if swaps.is_empty() {
        return Ok(());
    }
    let copied = swaps
        .iter()
        .try_fold(0usize, |sum, swap| sum.checked_add(swap.range.len()));
    if copied.is_none_or(|bytes| bytes > MAX_INSERT) {
        return Err(CommandError::new(TOO_MUCH_TEXT));
    }
    let (window, buffer) = ctx.editor.current();
    let rope = buffer.text();
    let len = rope.len();
    let texts: Vec<String> = swaps.iter().map(|swap| swapped(rope, swap)).collect();
    let edits: Vec<Replacement<'_>> = swaps
        .iter()
        .zip(&texts)
        .map(|(swap, text)| Replacement {
            range: swap.range.start..swap.range.end.min(len),
            text,
        })
        .collect();
    // A cursor at or in a swap's range ends after its new text, and a swap keeps the text's
    // length but for the line breaks added at the end, so the others stay. From where each
    // swap's own cursor ends, it goes where the swap says.
    let ends_at = |offset: usize| {
        let after = swaps.partition_point(|swap| swap.range.start <= offset);
        match after.checked_sub(1).map(|index| &swaps[index]) {
            Some(swap) if offset <= swap.range.end.min(len) => swap.range.end,
            _ => offset,
        }
    };
    let mut places: Vec<(usize, usize, Option<usize>)> = swaps
        .iter()
        .map(|swap| (ends_at(swap.from), swap.cursor, swap.mark))
        .collect();
    places.sort_by_key(|place| place.0);
    places.dedup_by_key(|place| place.0);
    let id = window.buffer();
    ctx.editor.apply_edits(id, &edits)?;
    ctx.request_redraw();
    let selections = &mut ctx.editor.current_mut().0.selections;
    selections.update(|selection| {
        let found = places.binary_search_by_key(&selection.cursor, |place| place.0);
        if let Ok(index) = found {
            let (_, cursor, mark) = places[index];
            selection.move_to(cursor);
            if mark.is_some() {
                selection.mark = mark;
            }
        }
        Ok::<(), ()>(())
    });
    Ok(())
}

/// The text `swap` puts in its range: the second thing, what is between, then the first,
/// with line breaks past the buffer's end.
fn swapped(rope: &Rope, swap: &Swap) -> String {
    let len = rope.len();
    let (range, middle) = (swap.range.clone(), swap.middle.clone());
    let mut text = String::with_capacity(range.len());
    for piece in [
        middle.end..range.end,
        middle.clone(),
        range.start..middle.start,
    ] {
        text.extend(rope.chunks_in_range(piece.start.min(len)..piece.end.min(len)));
        let added = piece.end.saturating_sub(piece.start.max(len));
        text.extend(std::iter::repeat_n('\n', added));
    }
    text
}

/// What finding a swap at a cursor signals.
type Fail = &'static str;

/// Where a step of `n` things from an offset ends, as Emacs's movers go: `forward-char`
/// fails at the buffer's edge, and `forward-word` stops there.
trait Mover {
    fn step(&self, offset: usize, n: isize, budget: &mut WalkBudget) -> Result<usize, Fail>;
}

/// Display clusters, as `forward-char` moves.
struct Chars<'a>(&'a DisplaySnapshot);

impl Mover for Chars<'_> {
    fn step(&self, offset: usize, n: isize, budget: &mut WalkBudget) -> Result<usize, Fail> {
        let mut at = Selection::at(offset);
        motion::move_clusters(self.0, &mut at, n, budget).map_err(Edge::message)?;
        if budget.is_spent() {
            return Err(TOO_MUCH);
        }
        Ok(at.cursor)
    }
}

/// Words, as `forward-word` moves.
struct Words<'a>(&'a DisplaySnapshot);

impl Mover for Words<'_> {
    fn step(&self, offset: usize, n: isize, budget: &mut WalkBudget) -> Result<usize, Fail> {
        let to = word::move_words(self.0, offset, n, budget);
        if budget.is_spent() {
            return Err(TOO_MUCH);
        }
        Ok(to)
    }
}

/// `a` and `b` in the text's order, each from its lower end, and whether `a` comes first;
/// an error if one is empty or they overlap.
fn apart(a: (usize, usize), b: (usize, usize)) -> Result<(Range<usize>, Range<usize>, bool), Fail> {
    let a = a.0.min(a.1)..a.0.max(a.1);
    let b = b.0.min(b.1)..b.0.max(b.1);
    let a_first = a.start <= b.start;
    let (first, second) = if a_first { (a, b) } else { (b, a) };
    if first.is_empty() || second.is_empty() || first.end > second.start {
        return Err(ScanError::NothingToTranspose.message());
    }
    Ok((first, second, a_first))
}

/// The swap at `selection`, from `at`, with the count `n`, as `transpose-subr` finds it with
/// `mover`.
fn swap_by(
    mover: &impl Mover,
    selection: &Selection,
    at: usize,
    n: isize,
    budget: &mut WalkBudget,
) -> Result<Swap, Fail> {
    // With 0, the thing a step on from each, then back.
    let around = |offset: usize, budget: &mut WalkBudget| -> Result<(usize, usize), Fail> {
        let on = mover.step(offset, 1, budget)?;
        Ok((on, mover.step(on, -1, budget)?))
    };
    if n == 0 {
        let mark = selection
            .mark
            .ok_or(ScanError::NothingToTranspose.message())?;
        let (first, second, cursor_first) = apart(around(at, budget)?, around(mark, budget)?)?;
        return Ok(Swap::exchanging(
            first,
            second,
            cursor_first,
            selection.cursor,
        ));
    }
    // The thing before point, a step back and one on; then N on from it, and back.
    let back = mover.step(at, -1, budget)?;
    let on = mover.step(back, 1, budget)?;
    let far = mover.step(if n > 0 { on } else { back }, n, budget)?;
    let near = mover.step(far, n.saturating_neg(), budget)?;
    let (first, second, _) = apart((back, on), (far, near))?;
    Ok(Swap::dragging(first, second, n, selection.cursor))
}

/// Makes at every cursor the swap `find` gives with the count `n`, and signals the first
/// cursor's error after the others have swapped.
fn swap_all(
    ctx: &mut Ctx<'_>,
    n: isize,
    find: impl Fn(&DisplaySnapshot, &Selection, &mut WalkBudget) -> Result<Swap, Fail>,
) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if n == 0 && window.selections.primary().mark.is_none() {
        return Err(CommandError::new(NO_MARK));
    }
    let display = buffer.display();
    let mut budget = WalkBudget::for_cursors(window.selections.len());
    let mut error = None;
    let mut swaps = Vec::new();
    for selection in window.selections.iter() {
        match find(&display, selection, &mut budget) {
            Ok(swap) => swaps.push(swap),
            Err(fail) => {
                error.get_or_insert(fail);
            }
        }
    }
    apply_swaps(ctx, swaps)?;
    error.map_or(Ok(()), |fail| Err(CommandError::new(fail)))
}

fn transpose_chars(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let n = args.count();
    let bare = args.raw().is_none();
    swap_all(ctx, n, |display, selection, budget| {
        let mut at = selection.cursor;
        // At a line's end with no argument, the two before point, as Emacs's: the buffer
        // line's, folded or not (ADR 0229).
        let row = display.buffer_point(at).row;
        let line_end = display.buffer_point_to_offset(TabPoint::new(row, usize::MAX), Bias::Left);
        if bare && at > 0 && at == line_end {
            at = motion::prev_cluster(display, at).unwrap_or(at);
        }
        swap_by(&Chars(display), selection, at, n, budget)
    })
}

fn transpose_words(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let n = args.count();
    swap_all(ctx, n, |display, selection, budget| {
        swap_by(&Words(display), selection, selection.cursor, n, budget)
    })
}

/// A buffer's lines, as `forward-line` with Emacs's `transpose-lines` finds them, folded or not
/// (ADR 0229): past the last line break, each line is a line break added at the buffer's end.
struct Lines<'a> {
    display: &'a DisplaySnapshot,
    /// The buffer's line breaks, the index of its last line.
    last: usize,
    len: usize,
}

impl<'a> Lines<'a> {
    fn new(display: &'a DisplaySnapshot) -> Self {
        Self {
            display,
            last: display.buffer_point(motion::buffer_end(display)).row,
            len: motion::buffer_end(display),
        }
    }

    fn row(&self, offset: usize) -> usize {
        self.display.buffer_point(offset).row
    }

    /// Where line `row` starts, with the line breaks added that it takes.
    fn start(&self, row: usize) -> usize {
        if row <= self.last {
            (self.display).buffer_point_to_offset(TabPoint::new(row, 0), Bias::Left)
        } else {
            self.len.saturating_add(row - self.last)
        }
    }

    /// The text of lines `rows`, each with its line break.
    fn span(&self, rows: Range<usize>) -> Range<usize> {
        self.start(rows.start)..self.start(rows.end)
    }
}

/// The swap `transpose-lines` makes at `selection` with the count `n`.
fn swap_lines(lines: &Lines<'_>, selection: &Selection, n: isize) -> Result<Swap, Fail> {
    let row = lines.row(selection.cursor);
    if n == 0 {
        let mark = selection
            .mark
            .ok_or(ScanError::NothingToTranspose.message())?;
        let mark_row = lines.row(mark);
        if row == mark_row {
            return Err(ScanError::NothingToTranspose.message());
        }
        let (first, second) = (row.min(mark_row), row.max(mark_row));
        return Ok(Swap::exchanging(
            lines.span(first..first + 1),
            lines.span(second..second + 1),
            row < mark_row,
            selection.cursor,
        ));
    }
    // The line above point, or the first line on it.
    let above = row.saturating_sub(1);
    let count = n.unsigned_abs();
    let (first, second) = if n > 0 {
        let past = above.saturating_add(1).saturating_add(count);
        (above..above + 1, above + 1..past)
    } else {
        let Some(start) = above.checked_sub(count) else {
            return Err(ScanError::NothingToTranspose.message());
        };
        (start..above, above..above + 1)
    };
    Ok(Swap::dragging(
        lines.span(first),
        lines.span(second),
        n,
        selection.cursor,
    ))
}

fn transpose_lines(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let n = args.count();
    swap_all(ctx, n, |display, selection, _| {
        swap_lines(&Lines::new(display), selection, n)
    })
}

#[cfg(test)]
mod tests;
