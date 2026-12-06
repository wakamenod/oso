//! `org-modern-mode` (ADR 0240): draws an Org buffer's heading stars and list bullets as the
//! glyphs the author's org-modern draws, a character a cell, or as typed, as Emacs's
//! buffer-local minor mode toggles. It changes no text, so it is `Look`.
//!
//! Must not depend on: `bindings`, threads or files.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::Editor;

/// `org-modern-mode`.
pub const COMMANDS: &[Command] = &[Command {
    name: "org-modern-mode",
    doc: "Toggle drawing the current Org buffer's stars and bullets as glyphs, as the org-modern package does.\n\nA positive prefix argument turns it on, zero or a negative one off. While it is on, a heading's last star is drawn as its level's bullet, ◉ ○ ◈ ◇ ✳, in the heading's colour, and its other stars as blanks, or as typed while org-indent-mode is on; a list's - and + bullets are drawn as ◦ and an indented * as •. Nothing moves and no text changes; src, example and export blocks keep their text as typed. An Org buffer opens with it on if [org] modern in the configuration says so, off unless set.",
    args: ArgSpec::Count,
    reach: Reach::Look,
    run: org_modern_mode,
    state: Some(modern),
}];

fn org_modern_mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let now = crate::commands::minor_mode_on(args, ctx.editor.org_modern(id));
    ctx.editor
        .set_org_modern(id, now)
        .map_err(CommandError::new)?;
    let state = if now { "enabled" } else { "disabled" };
    ctx.editor
        .message(format!("Org-Modern mode {state} in current buffer"));
    ctx.request_redraw();
    Ok(())
}

/// Whether the current buffer's stars and bullets are drawn as glyphs, for a menu's `[x]`.
fn modern(editor: &Editor) -> bool {
    editor.org_modern(editor.window().buffer())
}
