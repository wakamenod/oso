//! Markdown's heading motions (ADR 0286, PR 1): `C-c C-n` and `C-c C-p` to the next and the
//! previous heading, `C-c C-f` and `C-c C-b` to the next and the previous of the same level
//! under the same parent, and `C-c C-u` up to the parent, where Org's go (ADR 0228, step 10d).
//!
//! Must not depend on: `bindings`, threads or files.
//!
//! Where each goes is the core's motion by Markdown's headings: ATX headings at a line's start,
//! outside fenced code. Each cursor moves on its own. The commands only move, and are `Look`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::motion::{HeadingMotion, WalkBudget, move_by_markdown_headings};

use super::super::budget_left;

/// Markdown's heading motions.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "markdown-outline-next",
        doc: "Move to the start of the next Markdown heading, N times (to earlier ones if N is negative).\n\nA heading is one to six `#` then a space or a tab at a line's start, outside fenced code. Past the last heading, go to the end of the buffer.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next,
        state: None,
    },
    Command {
        name: "markdown-outline-previous",
        doc: "Move to the start of the previous Markdown heading, N times (to later ones if N is negative).\n\nBefore the first heading, go to the start of the buffer.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous,
        state: None,
    },
    Command {
        name: "markdown-outline-next-same-level",
        doc: "Move to the start of the next Markdown heading of this heading's level, N times, stopping at the last one under its parent.\n\nWith a negative N, move back as markdown-outline-previous-same-level. Before the first heading, go to the first.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_same_level,
        state: None,
    },
    Command {
        name: "markdown-outline-previous-same-level",
        doc: "Move to the start of the previous Markdown heading of this heading's level, N times, stopping at the first one under its parent.\n\nWith a negative N, move forward as markdown-outline-next-same-level. Before the first heading, go to the start of the buffer.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_same_level,
        state: None,
    },
    Command {
        name: "markdown-outline-up",
        doc: "Move to the start of the Markdown heading this one is under, N levels up.\n\nOn a heading of level 1, go to its start and say \"Already at top level of the outline\"; before the first heading, go to the line's start and say \"Before first heading\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: up,
        state: None,
    },
];

fn next(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::NextVisible, args.count())
}

fn previous(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(
        ctx,
        HeadingMotion::NextVisible,
        args.count().saturating_neg(),
    )
}

fn next_same_level(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::SameLevel, args.count())
}

fn previous_same_level(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::SameLevel, args.count().saturating_neg())
}

fn up(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::Up, args.count())
}

/// Moves every cursor `n` times by `motion`, from one budget. The first error a cursor met is
/// said, once they have all moved.
fn move_cursors(ctx: &mut Ctx<'_>, motion: HeadingMotion, n: isize) -> Result<(), CommandError> {
    let mut budget = WalkBudget::for_cursors(ctx.editor.window().selections.len());
    let (window, buffer) = ctx.editor.current_mut();
    let display = buffer.display();
    let update = window
        .selections
        .update(|selection| move_by_markdown_headings(&display, selection, motion, n, &mut budget));
    if update.changed {
        ctx.request_redraw();
    }
    if let Some(error) = update.error {
        return Err(CommandError::new(error.message()));
    }
    budget_left(budget)
}
