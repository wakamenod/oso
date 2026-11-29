//! Formatting the buffer through the language server, as Eglot's `eglot-format-buffer`
//! (ADR 0192, step 5): the command asks the host, which asks the server and applies its answer.
//!
//! Must not depend on: `app`, the window system or the servers; the host does the asking.
//!
//! - `Person`: answering can make the server run a program (shfmt, clang-format, RuboCop), and
//!   agents format with their own tools.
//! - No key (Q13), as `C-c` and a letter are the person's: `M-x` runs it. Never on a save (Q14).

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::ServerRequest;

pub const COMMANDS: &[Command] = &[Command {
    name: "lsp-format-buffer",
    doc: "Format the buffer through its language server, as Eglot's `eglot-format-buffer`.\n\nThe server is asked with the buffer's indentation: its level's width in spaces, or its tab width with tabs. Its answer applies whole or not at all, as one change to undo, every cursor kept in place, and the buffer is left unsaved; `C-x C-s` saves it. A buffer changed while the server answers is left as it is, so format again. It waits 30 seconds, and `C-g` stops it. It never runs on a save, and a buffer that may hold secrets is never sent.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: format_buffer,
    state: None,
}];

/// The host asks the buffer's server and applies its answer.
fn format_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let (window, buffer) = ctx.editor.current();
    if buffer.is_secret() {
        return Err(CommandError::new(
            "No server for a buffer that may hold secrets",
        ));
    }
    let id = window.buffer();
    ctx.editor.request_server(ServerRequest::Format(id));
    ctx.request_redraw();
    Ok(())
}
