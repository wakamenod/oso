//! `org-toggle-inline-images` and `markdown-toggle-inline-images` (ADR 0246, PR 8): show the
//! local pictures an Org or Markdown buffer's links name below their lines, or no longer, as
//! Emacs's `C-c C-x C-v` and markdown-mode's `C-c C-x C-i` do, for the whole buffer.
//!
//! Must not depend on: `bindings`, threads or files: the host reads the pictures.
//!
//! Each is `Person`: showing a picture may start the view helper, a process (ADR 0085).

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The two toggles, one a mode, which do the same.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "org-toggle-inline-images",
        doc: "Toggle showing the pictures the current Org buffer's links name, below their lines.\n\nA link with no description to a local picture file, [[file:x.png]] or file:x.png, shows its picture 500 pixels wide, or the window's text column if narrower, as Emacs does with org-image-actual-width set to 500. A relative path is from the Org file's directory. Addresses are never fetched. A file is read once its line shows, decoded by the view helper in its sandbox. A picture that is missing or cannot be read shows nothing. Off as a buffer opens. C-c C-x C-v.",
        args: ArgSpec::None,
        // Showing a picture may start the view helper, a process.
        reach: Reach::Person,
        run: toggle,
        state: None,
    },
    Command {
        name: "markdown-toggle-inline-images",
        doc: "Toggle showing the pictures the current Markdown buffer's images name, below their lines.\n\nAn image of a local picture file, ![alt](x.png), shows its picture at its own size, at most 700 pixels wide or the window's text column if narrower, as markdown-mode does with markdown-max-image-size set to 700. A relative path is from the Markdown file's directory. Addresses are never fetched. A file is read once its line shows, decoded by the view helper in its sandbox. A picture that is missing or cannot be read shows nothing. Off as a buffer opens. C-c C-x C-i.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle,
        state: None,
    },
];

fn toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let on = ctx
        .editor
        .toggle_inline_images()
        .map_err(CommandError::new)?;
    ctx.editor.message(if on {
        "Inline images on"
    } else {
        "Inline images off"
    });
    ctx.request_redraw();
    Ok(())
}
