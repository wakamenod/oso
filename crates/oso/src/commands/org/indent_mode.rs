//! `org-indent-mode` (ADR 0237): draws an Org buffer's lines after the prefixes Org's virtual
//! indentation gives them, or not, as Emacs's buffer-local minor mode toggles. It changes no
//! text, so it is `Look`.
//!
//! Must not depend on: `bindings`, threads or files.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::Editor;

/// `org-indent-mode`.
pub const COMMANDS: &[Command] = &[Command {
    name: "org-indent-mode",
    doc: "Toggle Org's virtual indentation in the current Org buffer, as Emacs's org-indent-mode does.\n\nA positive prefix argument turns it on, zero or a negative one off. While it is on, each line is drawn after blank cells that line it up under its heading's text, 2 for each level, and a list item's wrapped rows line up under its text; no text changes. An Org buffer opens with it on if its #+STARTUP says indent, off if it says noindent, and otherwise as [org] startup-indented in the configuration says, off unless set.",
    args: ArgSpec::Count,
    reach: Reach::Look,
    run: org_indent_mode,
    state: Some(indented),
}];

fn org_indent_mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let now = crate::commands::minor_mode_on(args, ctx.editor.org_indented(id));
    ctx.editor
        .set_org_indented(id, now)
        .map_err(CommandError::new)?;
    let state = if now { "enabled" } else { "disabled" };
    ctx.editor
        .message(format!("Org-Indent mode {state} in current buffer"));
    ctx.request_redraw();
    Ok(())
}

/// Whether the current buffer's lines are drawn after Org's prefixes, for a menu's `[x]`.
fn indented(editor: &Editor) -> bool {
    editor.org_indented(editor.window().buffer())
}
