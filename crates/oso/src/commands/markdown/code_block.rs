//! `C-c '` in Markdown (`markdown-edit-code-block`, ADR 0286, PR 3): the fenced code block at
//! point in a buffer of its own, in its language's mode, and that buffer's keys, as Org's src
//! edit buffer's: `C-c '` writes the code back and goes back, `C-x C-s` writes it back and
//! stays, `C-c C-k` drops it.
//!
//! Must not depend on: `bindings`, threads or files.
//!
//! The block's reading and writing are the core's; these only run them. Opening shows a buffer
//! and changes no text, so it is `Look`; writing back edits the source, so it is `Change`.
//! Dropping throws away what the person typed, as `kill-buffer` may, so it is `Person`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::CodeBlockError;

/// Markdown's code block commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "markdown-edit-code-block",
        doc: "Edit the fenced code block at point in a buffer of its own, in the mode its info string's first word names.\n\nThe buffer, `*Code: NAME [lang]*`, holds the code without the fence's indentation. There `C-c '` writes it back and returns, `C-x C-s` writes it back and stays, and `C-c C-k` drops it. Writing back refuses if the block changed in the Markdown buffer since it was read. On a block that is open already, it goes to its buffer.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: edit,
        state: None,
    },
    Command {
        name: "markdown-code-block-exit",
        doc: "Write the code back into its Markdown block, then return there and kill this buffer.\n\nThe block's fences grow when the code holds a run of their mark as long as they are. Nothing is written to disk.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: exit,
        state: None,
    },
    Command {
        name: "markdown-code-block-save",
        doc: "Write the code back into its Markdown block and stay in this buffer.\n\nNothing is written to disk: save the Markdown buffer for that.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: save,
        state: None,
    },
    Command {
        name: "markdown-code-block-abort",
        doc: "Drop this code block's buffer and return to its Markdown block, writing nothing back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: abort,
        state: None,
    },
];

fn edit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, |editor| editor.markdown_edit_code_block())
}

fn exit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, |editor| editor.write_back_code_block(true))
}

fn save(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, |editor| editor.write_back_code_block(false))?;
    ctx.editor.message("Code written back into its block");
    Ok(())
}

fn abort(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, |editor| editor.drop_code_block())
}

/// Runs `work`, and redraws once it did something.
fn ran(
    ctx: &mut Ctx<'_>,
    work: impl FnOnce(&mut oso_core::editor::Editor) -> Result<(), CodeBlockError>,
) -> Result<(), CommandError> {
    work(ctx.editor).map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}
