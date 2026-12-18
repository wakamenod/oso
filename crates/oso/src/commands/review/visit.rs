//! Jumping to the source from a review (ADR 0122, "Jump to the source", step 3, part three):
//! `RET` on a row opens the file at the line it shows where that file is the version under
//! review, else that version read-only (ADR 0321); `o` the checkout's file whatever its version;
//! `M-RET` the line's own side as the review read it and `C-u RET` the old side, both read-only.
//! The
//! command finds what the row is and asks the host, which carries the line to the file's text
//! now on the review's thread and picks the window.
//!
//! Must not depend on: the host's threads, git or the file system; this reads the rows and the
//! model.
//!
//! - It is `Person`: it opens files and makes a buffer of a side, which may reach a file the
//!   agent channel should not open for itself (ADR 0085).
//! - Every row but a filler and the title's goes somewhere: a line to itself, of whichever side; a hunk's
//!   header to its first line; a file's header or note to its first line; a comment to the line
//!   or hunk it is on, an outdated one to the file's first line. In a pane, a row is of that
//!   pane's side (Q3).

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{ReviewRequest, VisitTo};
use oso_core::review::{Anchor, RowKind, Side};

use super::current_review;

/// The commands that jump to the source.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "review-visit",
        doc: "Open the file of the review's line at the primary cursor, at that line, in another window (`RET`).\n\nThe line is carried through the edits made to the file since the review read it, and one changed since goes to the start of what replaced it. A removed line goes to where it was removed; a hunk's header to its first line; a file's header to the file's first line; a comment to its line. In a review whose new side is not the work tree, as of a commit, a range, the staged changes or a pull request not checked out here, it opens the checkout's file only when that file is the version under review, and else shows that version read-only: `o` opens the checkout's file. With a prefix argument, it shows the old side read-only, at the line.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: review_visit,
        state: None,
    },
    Command {
        name: "review-visit-side",
        doc: "Show the side of the review's line at the primary cursor as the review read it, read-only, at that line (`M-RET`).\n\nA removed line shows the old side, any other line and a header the new one, and a comment the side of its line. `RET` goes to the file as it is now where it is the version under review, and `o` to the file as checked out now.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: review_visit_side,
        state: None,
    },
    Command {
        name: "review-visit-checkout",
        doc: "Open the checkout's file of the review's line at the primary cursor, at that line, whatever its version (`o`).\n\nThe line is carried through the edits made to the file since the review read it. In a review of the work tree it is `RET`; in a review whose new side is a commit, a range, the staged changes or a pull request not checked out here, the file may be another version than the one under review, and the echo area says so.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: review_visit_checkout,
        state: None,
    },
];

fn review_visit(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let to = if args.raw().is_some() {
        VisitTo::OldSide
    } else {
        VisitTo::Source
    };
    visit(ctx, to)
}

fn review_visit_side(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    visit(ctx, VisitTo::Side)
}

fn review_visit_checkout(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    visit(ctx, VisitTo::Checkout)
}

/// Asks the host to go to the row at the primary cursor, where `to` says.
fn visit(ctx: &mut Ctx<'_>, to: VisitTo) -> Result<(), CommandError> {
    let review = current_review(ctx)?;
    let old_side = to == VisitTo::OldSide;
    let (window, buffer) = ctx.editor.current();
    let rows = (ctx.editor.review_rows_of(window.buffer()))
        .ok_or_else(|| CommandError::new("Not in a review"))?;
    let line = (buffer.text())
        .offset_to_point(window.selections.primary().cursor)
        .row;
    // The title's rows are of no file.
    let row = (rows.at(line))
        .filter(|row| !row.path.is_empty())
        .ok_or_else(|| CommandError::new("Nothing to visit here"))?;
    let model = ctx.editor.review(review);
    let shape = model.and_then(|model| model.file(row.path));
    let hunk_start = |index: usize| {
        let hunk = shape.and_then(|shape| shape.hunks().get(index))?;
        // A hunk that adds nothing goes to where it removed its lines.
        Some(if old_side {
            (Side::Old, hunk.old_start)
        } else {
            (Side::New, hunk.new_start)
        })
    };
    let first = (if old_side { Side::Old } else { Side::New }, 1);
    let (side, number) = match row.kind {
        RowKind::Lines { .. } => row
            .line()
            .ok_or_else(|| CommandError::new("Nothing to visit here"))?,
        RowKind::Context { .. } => {
            let (old, new) = row
                .context()
                .ok_or_else(|| CommandError::new("Nothing to visit here"))?;
            if old_side {
                (Side::Old, old)
            } else {
                (Side::New, new)
            }
        }
        // A gap goes to the first line it hides.
        RowKind::Gap { old, new, .. } => {
            if old_side {
                (Side::Old, old)
            } else {
                (Side::New, new)
            }
        }
        RowKind::Hunk { hunk } => hunk_start(hunk).unwrap_or(first),
        RowKind::File | RowKind::Note | RowKind::Message => first,
        RowKind::Label { comment } | RowKind::Card { comment } => {
            let found = (model.into_iter())
                .flat_map(|model| model.comments_on(row.path))
                .find(|found| found.id() == comment);
            match found {
                Some(found) if !found.is_outdated() => match found.anchor() {
                    Anchor::Line { side, number } => (side, number),
                    Anchor::Hunk { index } => hunk_start(index).unwrap_or(first),
                },
                _ => first,
            }
        }
        RowKind::Filler => return Err(CommandError::new("Nothing to visit here")),
    };
    ctx.editor.request_review(ReviewRequest::Visit {
        review,
        path: row.path.into(),
        side,
        number,
        to,
    });
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
#[path = "visit_tests.rs"]
mod tests;
