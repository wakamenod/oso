//! `C-c C-c` in Markdown (`markdown-table-align`, ADR 0286, PR 2): the table at each cursor
//! aligned, its pipes lined up in display cells.
//!
//! Must not depend on: `bindings`, threads or files.
//!
//! The aligning is the core's; this only runs it. It edits buffer text, so it is `Change`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// Markdown's table commands.
pub const COMMANDS: &[Command] = &[Command {
    name: "markdown-table-align",
    doc: "Align the Markdown table at point: pad each column's cells to the widest, a full-width character counting two cells, so that the pipes line up.\n\nThe separator row keeps its colons, which say how the column is padded. Every row gets as many cells as the widest, and the first row's indentation. Each cursor stays in its cell's text, and the table at each cursor is aligned once. A table inside fenced code is none.",
    args: ArgSpec::None,
    reach: Reach::Change,
    run: align,
    state: None,
}];

fn align(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .markdown_align_table()
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}
