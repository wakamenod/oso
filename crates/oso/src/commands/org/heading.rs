//! Org mode's heading motions (ADR 0228, step 10d): `C-c C-n` and `C-c C-p` to the next and the
//! previous heading that shows, `C-c C-f` and `C-c C-b` to the next and the previous of the
//! same level under the same parent, and `C-c C-u` up to the parent, as Org 9.8 moves point.
//!
//! Must not depend on: `bindings`, threads or files.
//!
//! Where each goes is the core's motion by headings. Each cursor moves as Emacs's point would.
//! The commands only move, and are `Look`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::motion::{HeadingMotion, WalkBudget, move_by_headings};

use super::super::budget_left;

/// Org's heading motions.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "org-next-visible-heading",
        doc: "Move to the start of the next Org heading that shows, N times (to earlier ones if N is negative), as Emacs's org-next-visible-heading does.\n\nA heading is a line of stars then a space. Past the last heading, go to the end of the buffer.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_visible,
        state: None,
    },
    Command {
        name: "org-previous-visible-heading",
        doc: "Move to the start of the previous Org heading that shows, N times (to later ones if N is negative), as Emacs's org-previous-visible-heading does.\n\nBefore the first heading, go to the start of the buffer.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_visible,
        state: None,
    },
    Command {
        name: "org-forward-heading-same-level",
        doc: "Move to the start of the next Org heading of this heading's level that shows, N times, stopping at the last one under its parent, as Emacs's org-forward-heading-same-level does.\n\nWith a negative N, move back as org-backward-heading-same-level. Before the first heading, go to the first.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: forward_same_level,
        state: None,
    },
    Command {
        name: "org-backward-heading-same-level",
        doc: "Move to the start of the previous Org heading of this heading's level that shows, N times, stopping at the first one under its parent, as Emacs's org-backward-heading-same-level does.\n\nWith a negative N, move forward as org-forward-heading-same-level. Before the first heading, go to the start of the buffer.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: backward_same_level,
        state: None,
    },
    Command {
        name: "org-up-heading",
        doc: "Move to the start of the Org heading this one is under, N levels up, as Emacs's org-up-heading (outline-up-heading) does.\n\nOn a heading of level 1, go to its start and say \"Already at top level of the outline\"; before the first heading, go to the line's start and say \"Before first heading\".",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: up,
        state: None,
    },
];

fn next_visible(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::NextVisible, args.count())
}

fn previous_visible(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(
        ctx,
        HeadingMotion::NextVisible,
        args.count().saturating_neg(),
    )
}

fn forward_same_level(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::SameLevel, args.count())
}

fn backward_same_level(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::SameLevel, args.count().saturating_neg())
}

fn up(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, HeadingMotion::Up, args.count())
}

/// Moves every cursor `n` times by `motion`, as each would move as Emacs's point, from one
/// budget. The first error a cursor met is said, once they have all moved.
fn move_cursors(ctx: &mut Ctx<'_>, motion: HeadingMotion, n: isize) -> Result<(), CommandError> {
    let mut budget = WalkBudget::for_cursors(ctx.editor.window().selections.len());
    let (window, buffer) = ctx.editor.current_mut();
    let display = buffer.display();
    let update = window
        .selections
        .update(|selection| move_by_headings(&display, selection, motion, n, &mut budget));
    if update.changed {
        ctx.request_redraw();
    }
    if let Some(error) = update.error {
        return Err(CommandError::new(error.message()));
    }
    budget_left(budget)
}
