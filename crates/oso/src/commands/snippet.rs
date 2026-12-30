//! Going between the stops of a snippet that a completion put in (ADR 0379): to the next, to the
//! one before, and ending it. Their keys are a layer above the buffer's while stops are left
//! (`bindings::snippet`).
//!
//! Must not depend on: winit, the GPU or the host's servers; the editor keeps the snippet.
//!
//! The stops are the person's to fill in, which an agent never sees, so each is `Person`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The snippet's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "snippet-next",
        doc: "Go to the next place to fill in of what a completion put in, its text selected so that typing replaces it.\n\nAfter the last one, go to where it ends.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: next,
        state: None,
    },
    Command {
        name: "snippet-previous",
        doc: "Go to the place to fill in before this one, its text selected so that typing replaces it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: previous,
        state: None,
    },
    Command {
        name: "snippet-quit",
        doc: "Stop filling in what a completion put in, and leave its text and the cursor as they are.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: quit,
        state: None,
    },
];

/// Says so if no snippet was there to act on.
fn acted(ctx: &mut Ctx<'_>, acted: bool) -> Result<(), CommandError> {
    ctx.request_redraw();
    if acted {
        Ok(())
    } else {
        Err(CommandError::new("Nothing to fill in here"))
    }
}

fn next(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let went = ctx.editor.snippet_next();
    acted(ctx, went)
}

fn previous(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let went = ctx.editor.snippet_previous();
    acted(ctx, went)
}

fn quit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let ended = ctx.editor.snippet_quit();
    acted(ctx, ended)
}
