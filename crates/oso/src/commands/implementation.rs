//! Going to an implementation through the language server (ADR 0316): the command asks the
//! host, which asks the server and goes to its answer's place, or lists several, as
//! `lsp-find-definition` does.
//!
//! Must not depend on: winit, the GPU, `bindings` or the host's servers; the host does the
//! asking.
//!
//! - `Look`, as `lsp-find-definition`: it asks a running server about a buffer it knows, and
//!   moves; the agent's goes to the first of several and opens it as its `open` does.
//! - No key, as `C-c` and a letter are the person's: `M-x` runs it.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::ServerRequest;

pub const COMMANDS: &[Command] = &[Command {
    name: "lsp-find-implementation",
    doc: "Go to the implementation of what is at point, as the language server finds it: the types that implement a trait or an interface, or the bodies of a method declared there.\n\nThe server is asked about the primary cursor; one cursor is left at the implementation. Several are listed as `lsp-find-definition` lists definitions, each row `path:line: text` with a preview of its place, and `RET` goes to the one picked; the agent's goes to the first and says how many there are. The place left is kept in the window's history, which `lsp-go-back` goes back through, and on the mark ring. It has no key. A server that does not find implementations says so, and a buffer that may hold secrets is never asked about.",
    args: ArgSpec::None,
    reach: Reach::Look,
    run: find_implementation,
    state: None,
}];

/// Asks the host for the implementations at the primary cursor; it says whether a server
/// follows the buffer.
fn find_implementation(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.is_secret() {
        return Err(CommandError::new(
            "No server for a buffer that may hold secrets",
        ));
    }
    let at = ctx.editor.ask_at();
    ctx.editor.request_server(ServerRequest::Implementation(at));
    Ok(())
}
