//! Commands that move point by number, to a character or a column, and keep a goal column, as
//! Emacs's `goto-char`, `move-to-column` and `set-goal-column` do (ADR 0190, step 6).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and does not know its keys.
//!
//! - `goto-char` and `move-to-column` read their number in a prompt, or take a numeric prefix
//!   argument in its place, as `goto-line` does.
//! - `goto-char` leaves one cursor, as `goto-line` does; `move-to-column` moves every cursor on
//!   its own line. Both keep a shown region and grow it, and select with Shift (ADR 0071).
//! - The goal column is the buffer's, as Emacs's buffer-local `goal-column`: `next-line` and
//!   `previous-line` go to it while it is set. A restart does not carry it.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::display_map::TabPoint;
use oso_core::motion;
use oso_core::sum_tree::Bias;

use super::motion::move_cursors;

/// The commands of point by number and the goal column.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "goto-char",
        doc: "Move point to character N, counting from 1.\n\nN is read in a prompt, or given as a numeric prefix argument. A number before the first character goes to the start, and one past the last to the end. Point stops at the start of the cluster the character is in, so a combining mark goes with its letter. Every cursor goes there, and they become one.",
        args: ArgSpec::Number {
            prompt: "Goto char: ",
            history: "goto-char",
        },
        reach: Reach::Look,
        run: goto_char,
        state: None,
    },
    Command {
        name: "move-to-column",
        doc: "Move point to display column N on its line, counting cells from 0.\n\nN is read in a prompt, or given as a numeric prefix argument. A column inside a tab or a wide character goes past it, and one past the line's end stops there. Every cursor moves on its own line.",
        args: ArgSpec::Number {
            prompt: "Move to column: ",
            history: "move-to-column",
        },
        reach: Reach::Look,
        run: move_to_column,
        state: None,
    },
    Command {
        name: "set-goal-column",
        doc: "Make the primary cursor's display column the buffer's goal column.\n\n`next-line` and `previous-line` then go to that column in every line they reach, as long as it is set. With a prefix argument, clear it.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: set_goal_column,
        state: None,
    },
];

/// What `goto-char` and `move-to-column` say with no number, from the agent channel.
fn needs(name: &str, what: &str) -> CommandError {
    CommandError::new(format!("{name} needs a {what} number"))
}

/// `n` as a count from 0: 0 for a negative one, and as far as it goes for a huge one.
fn from_zero(n: i64) -> usize {
    usize::try_from(n.max(0)).unwrap_or(usize::MAX)
}

fn goto_char(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // A numeric prefix argument comes as the answer too: the dispatcher reads none then.
    let Some(n) = ctx.number() else {
        return Err(needs("goto-char", "character"));
    };
    let offset = ctx
        .editor
        .current()
        .1
        .text()
        .char_to_offset(from_zero(n.saturating_sub(1)));
    // Every cursor goes there, so they merge into one, as with `goto-line`; no mark is set.
    move_cursors(ctx, |display, s| {
        s.move_to(motion::cluster_start(display, offset));
        Ok(())
    })
}

fn move_to_column(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(n) = ctx.number() else {
        return Err(needs("move-to-column", "column"));
    };
    let column = from_zero(n);
    move_cursors(ctx, |display, s| {
        // On the buffer line, folded or not, as Emacs's (ADR 0229); past a tab or a wide
        // character the column lands in, as Emacs's does.
        let row = display.buffer_point(s.cursor).row;
        let point = TabPoint::new(row, column);
        s.move_to(display.buffer_point_to_offset(point, Bias::Right));
        Ok(())
    })
}

fn set_goal_column(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    let goal = match args.raw() {
        Some(_) => None,
        None => {
            let cursor = window.selections.primary().cursor;
            Some(buffer.display().offset_to_display_point(cursor).column)
        }
    };
    let id = window.buffer();
    if let Some(buffer) = ctx.editor.buffer_mut(id) {
        buffer.set_goal_column(goal);
    }
    ctx.editor.message(match goal {
        Some(column) => format!("Goal column {column} (use C-u C-x C-n to unset it)"),
        None => "No goal column".to_owned(),
    });
    Ok(())
}

#[cfg(test)]
mod tests;
