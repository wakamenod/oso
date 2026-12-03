//! Where `RET` closes the block a line opens with an `end` of its own (ADR 0217), as Vim's
//! endwise does: the lexer tells whether the text before the cursor opened a block with a
//! keyword that is still open, and reads on from the cursor for the `end` that closes it.
//!
//! Must not depend on: `buffer` or the editor; it reads a rope.
//!
//! The `end` that closes the block, by the keywords' nesting, is its own when its line is
//! indented at least as deep as the line that opens the block; one further left belongs to a
//! block around it, and the block has none. Reading on stops at that `end`, at the end of the
//! text, or past [`SCAN_READ`], where the block counts as closed.

use super::{Frame, Inside, Kind, Ruby};
use crate::indent::pass::{Pass, pass_at};
use crate::indent::{Budget, Settings};
use crate::rope::Rope;

/// The most bytes read on from one cursor for the `end` of the block it opened: past them, the
/// block counts as closed, and `RET` adds none.
pub(crate) const SCAN_READ: usize = 64 << 10;

/// The most bytes one command reads on for, all its cursors together: past them, a cursor's
/// block counts as closed. Within the command's budget, as the rules' reads are.
pub(crate) const COMMAND_SCAN_READ: usize = 256 << 10;

/// What reading on from the cursor found.
enum Found {
    /// The block's own `end`.
    Own,
    /// No `end` of its own: one that belongs to a block around it, or the end of the code.
    None,
    /// Nothing the rules can tell by.
    Unsure,
}

/// For each of `offsets`, ascending cursors with only spaces and tabs after them on their
/// lines, the column of the `end` that `RET` there adds on a line of its own, or none: the
/// text before the cursor opens a block with a keyword (`def`, `if`, `do` and their kin, not a
/// modifier nor a block it closes itself), outside any string, comment or heredoc, and the
/// block has no `end` of its own yet. Within `budget`; past it, none.
pub(crate) fn ends(
    rope: &Rope,
    settings: Settings,
    offsets: &[usize],
    budget: &mut Budget,
) -> Vec<Option<usize>> {
    let mut ends = Vec::with_capacity(offsets.len());
    let mut pass: Option<Pass<'_, Ruby>> = None;
    let mut left = COMMAND_SCAN_READ;
    for &at in offsets {
        let start = rope.line_start(rope.offset_to_point(at).row);
        let found = pass_at(rope, settings, start, pass.take(), false, budget)
            .and_then(|line| pass_at(rope, settings, at, Some(line), true, budget));
        let Some(found) = found else {
            ends.push(None);
            continue;
        };
        ends.push(end_of(&found, settings, budget, &mut left));
        pass = Some(found);
    }
    ends
}

/// The column of the `end` that the block opened before the cursor `pass` stands at needs, or
/// none. Reading on takes from `budget` and from `left`, what the command may still read on.
fn end_of(
    pass: &Pass<'_, Ruby>,
    settings: Settings,
    budget: &mut Budget,
    left: &mut usize,
) -> Option<usize> {
    let lexer = &pass.lexer;
    if lexer.inside != Inside::Code || lexer.deeper > 0 {
        return None;
    }
    let index = lexer.open.len().checked_sub(1)?;
    let frame = lexer.open[index];
    // The innermost frame, opened on this line: a bracket after the block (`if f(`) is not.
    if index < lexer.kept || !matches!(frame.kind, Kind::Word(_)) {
        return None;
    }
    let opener = lexer.last_indent;
    // Copying the lexer's frames counts as reading them.
    let copied = lexer.open.len() * std::mem::size_of::<Frame>();
    let given = budget.left.min(SCAN_READ).min(*left);
    if given <= copied {
        return None;
    }
    budget.spend(copied);
    *left -= copied;
    let given = given - copied;
    let mut cap = Budget::with_limit(given);
    let mut on = pass.fork();
    let mut found = Found::None;
    let read = on.read_until(settings, &mut cap, |lexer, column| {
        if lexer.kept <= index {
            found = if column >= opener {
                Found::Own
            } else {
                Found::None
            };
            return true;
        }
        match lexer.inside {
            Inside::Lost => {
                found = Found::Unsure;
                true
            }
            Inside::Data => true,
            _ => false,
        }
    });
    budget.spend(given - cap.left);
    *left -= given - cap.left;
    match (read, found) {
        (Some(_), Found::None) => Some(frame.close),
        _ => None,
    }
}
