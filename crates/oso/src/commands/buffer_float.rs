//! The commands of a float that shows a buffer (ADR 0193): closing it. `C-v`, `M-v`, `SPC` and
//! `DEL` scroll it with the window's own scrolling commands, as it is the selected window.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The buffer float's commands.
pub const COMMANDS: &[Command] = &[Command {
    name: "buffer-float-close",
    doc: "Close the float that shows a buffer, and nothing more.\n\nThe window it came from is selected again; its buffer stays, its owner's.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: close,
    state: None,
}];

fn close(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.buffer_float().is_none() {
        return Err(CommandError::new("No float is open"));
    }
    ctx.editor.close_buffer_float();
    ctx.request_redraw();
    Ok(())
}
