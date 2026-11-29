//! A review's motions by its rows (ADR 0122, "Keys"): every cursor of the selected window to
//! the next or previous hunk or file, `n` and `p` showing the hunk gone to a quarter of the
//! window down (ADR 0201); comments and the files pane move by [`seek`] too.
//!
//! Must not depend on: `app`, `dispatch` or winit; commands act on the editor.

use oso_core::command::{Args, CommandError, Ctx};
use oso_core::review::Seek;
use oso_core::window::Recenter;

use super::current_review;

/// Moves every cursor `count` times to the next row `to` seeks, back for a negative count, as
/// far as each goes, failing with `edge` if one stopped short.
pub(crate) fn seek(
    ctx: &mut Ctx<'_>,
    to: Seek,
    count: isize,
    edge: &str,
) -> Result<(), CommandError> {
    current_review(ctx)?;
    // A clone of the rows is O(1): they are shared. A pane has rows of its own.
    let Some(rows) = ctx
        .editor
        .review_rows_of(ctx.editor.window().buffer())
        .cloned()
    else {
        return Err(CommandError::new("Not in a review"));
    };
    seek_in(ctx, &rows, to, count, edge)
}

/// [`seek`] by `rows`, those of the selected window's buffer.
pub(crate) fn seek_in(
    ctx: &mut Ctx<'_>,
    rows: &oso_core::review::Rows,
    to: Seek,
    count: isize,
    edge: &str,
) -> Result<(), CommandError> {
    let forward = count >= 0;
    let steps = count.unsigned_abs();
    let (window, buffer) = ctx.editor.current_mut();
    let text = buffer.text().clone();
    let mut short = false;
    let update = window.selections.update(|selection| {
        let mut line = text.offset_to_point(selection.cursor).row;
        for _ in 0..steps {
            match rows.seek(line, to, forward) {
                Some(next) => line = next,
                None => {
                    short = true;
                    break;
                }
            }
        }
        selection.move_to(text.line_start(line));
        Ok::<(), ()>(())
    });
    if update.changed {
        ctx.request_redraw();
    }
    if short {
        return Err(CommandError::new(edge.to_owned()));
    }
    Ok(())
}

pub(super) fn review_next_hunk(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    seek_hunk(ctx, args.count())
}

pub(super) fn review_previous_hunk(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    seek_hunk(ctx, args.count().saturating_neg())
}

/// Moves `count` hunks, and shows the hunk gone to a quarter of the window down, so that the
/// lines before it show too and its own below (ADR 0201, the author's choice).
fn seek_hunk(ctx: &mut Ctx<'_>, count: isize) -> Result<(), CommandError> {
    let edge = if count >= 0 {
        "No next hunk"
    } else {
        "No hunk before"
    };
    let before = ctx.editor.window().selections.primary().cursor;
    let moved = seek(ctx, Seek::Hunk, count, edge);
    // Short of `count` hunks, the cursor may still have gone as far as it could.
    if ctx.editor.window().selections.primary().cursor != before {
        let quarter = ctx.editor.window().size().rows / 4;
        let line = Recenter::Line(isize::try_from(quarter).unwrap_or(0));
        if ctx.editor.recenter(line) {
            ctx.request_redraw();
        }
    }
    moved
}

pub(super) fn review_next_file(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let count = args.count();
    seek(
        ctx,
        Seek::File,
        count,
        if count >= 0 {
            "No next file"
        } else {
            "No file before"
        },
    )
}

pub(super) fn review_previous_file(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let count = args.count().saturating_neg();
    seek(
        ctx,
        Seek::File,
        count,
        if count >= 0 {
            "No next file"
        } else {
            "No file before"
        },
    )
}
