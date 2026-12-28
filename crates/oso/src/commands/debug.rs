//! Breakpoints (ADR 0371): `debug-toggle-breakpoint` sets one or takes it away, and
//! `debug-list-breakpoints` lists a project's.
//!
//! Must not depend on: processes, the file system or `bindings`.
//!
//! - Each is `Person`: no agent sets a breakpoint, or learns of one.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

pub const COMMANDS: &[Command] = &[
    Command {
        name: "debug-toggle-breakpoint",
        doc: "Set a breakpoint on this line, where a debugger is to stop, or take the one here away.\n\nIt shows as a dot at the left of the line, and goes with the line as you edit. With several cursors it sets one on each of their lines that has none, or takes them all away if each has one. A file that you close keeps its breakpoints until oso ends. No command starts a debugger yet.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle,
        state: None,
    },
    Command {
        name: "debug-list-breakpoints",
        doc: "List the breakpoints of this buffer's project in a buffer, those of files not open too.\n\nThere `RET` goes to one, `C-o` shows it beside, and `g` makes the list again. Files that may hold secrets are counted and not shown.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list,
        state: None,
    },
];

fn toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.toggle_breakpoints().map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.list_breakpoints().map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}
