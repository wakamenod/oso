//! Commands that comment code out and back in, as Emacs's `comment-dwim`, `comment-line`,
//! `comment-region`, `uncomment-region`, `comment-or-uncomment-region` and `comment-kill`
//! (ADR 0224).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and does not know its keys.
//!
//! The markers are the buffer's mode's, and the lines are changed at every cursor as one edit, in
//! `oso_core::editor`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::editor::{CommentAct, CommentError};

use super::MAX_INSERT;

/// The comment commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "comment-dwim",
        doc: "Comment or uncomment the region, or add a comment to the line, at every cursor.\n\nWith the region shown, comment its lines, or uncomment them if every line with text in it is commented. With none, on a line with code, go to the line's comment, or add one a space after the code; on a blank line, indent it and start a comment. With `C-u` and no region shown, kill the line's comment (`comment-kill`), and with a number N, the comments of N lines. The markers are the buffer's mode's: `//`, `#` or `%`, or around each line `/* */` or `<!-- -->`. JSON and the text modes have none.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: comment_dwim,
        state: None,
    },
    Command {
        name: "comment-line",
        doc: "Comment or uncomment the line at every cursor, then move to the next line.\n\nWith N, the N lines from the cursor's, and with a negative N, the cursor's line and those before it, then the line before them. With the region shown, its lines, and point stays. The lines are uncommented if every line with text among them is commented, and commented otherwise.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: comment_line,
        state: None,
    },
    Command {
        name: "comment-region",
        doc: "Comment out every line in each cursor's region, shown or not.\n\nThe markers go at the least indentation of the region's lines, each followed by a space. A line already commented is commented again; blank lines are left as they are.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: comment_region,
        state: None,
    },
    Command {
        name: "uncomment-region",
        doc: "Uncomment every commented line in each cursor's region, shown or not.\n\nEach line loses its comment's markers and one space after the start, and before the end of a block comment.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: uncomment_region,
        state: None,
    },
    Command {
        name: "comment-or-uncomment-region",
        doc: "Comment out the lines in each cursor's region, or uncomment them if every line with text is commented.\n\nThe region need not be shown. This is what `M-;` does with the region shown.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: comment_or_uncomment_region,
        state: None,
    },
    Command {
        name: "comment-kill",
        doc: "Kill the comment on the line of every cursor, with the spaces before it.\n\nWith N, on N lines from the cursor's; with a negative N, on the cursor's line and those before it. A line's comment is the first comment marker on it outside a string.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: comment_kill,
        state: None,
    },
];

/// The message of a comment command that changed nothing.
fn failed(error: CommentError) -> CommandError {
    CommandError::new(error.to_string())
}

/// `M-;`: with a prefix argument and no region shown, `C-u M-;`, kills the comment of the cursors'
/// lines, as Emacs's `comment-dwim` does: of one line for `C-u`, of N for a number.
fn comment_dwim(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let set = &ctx.editor.window().selections;
    let shown = set.mark_active().is_active() && set.iter().any(|s| !s.range().is_empty());
    if let Some(prefix) = args.raw().filter(|_| !shown) {
        let lines = match prefix {
            Prefix::Universal(_) => 1,
            _ => prefix.value(),
        };
        ctx.editor.comment_kill(lines).map_err(failed)?;
    } else {
        ctx.editor.comment_dwim(MAX_INSERT).map_err(failed)?;
    }
    ctx.request_redraw();
    Ok(())
}

fn comment_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    ctx.editor
        .comment_line(args.count(), MAX_INSERT)
        .map_err(failed)?;
    ctx.request_redraw();
    Ok(())
}

fn comment_region(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .comment_region(CommentAct::Comment, MAX_INSERT)
        .map_err(failed)?;
    ctx.request_redraw();
    Ok(())
}

fn uncomment_region(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .comment_region(CommentAct::Uncomment, MAX_INSERT)
        .map_err(failed)?;
    ctx.request_redraw();
    Ok(())
}

fn comment_or_uncomment_region(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .comment_region(CommentAct::Toggle, MAX_INSERT)
        .map_err(failed)?;
    ctx.request_redraw();
    Ok(())
}

fn comment_kill(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    ctx.editor.comment_kill(args.count()).map_err(failed)?;
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
