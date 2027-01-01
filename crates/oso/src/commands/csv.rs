//! The commands that say how the text of a CSV buffer is read in columns (ADR 0384).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state and
//! does not know its keys.

use std::sync::Arc;

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::csv::Separator;

/// The list `csv-set-separator` completes over, which the host gives the editor once.
pub const SEPARATORS_LIST: &str = "csv-separators";

/// The answer that reads the text as no table.
const NONE: &str = "none";

/// What a command says in a buffer that is not in CSV mode.
const NOT_CSV: &str = "This buffer is not in CSV mode";

/// The rows of [`SEPARATORS_LIST`]: each separator, and none.
pub fn separator_rows() -> Arc<[Candidate]> {
    let separators = Separator::ALL.into_iter().map(|separator| {
        let sign = match separator {
            Separator::Comma => ",",
            Separator::Semicolon => ";",
            Separator::Tab => "As TSV files have",
            Separator::Bar => "|",
        };
        Candidate::new(separator.name(), "", sign)
    });
    let none = Candidate::new(NONE, "", "No columns: the text as it is");
    separators.chain([none]).collect()
}

/// The commands for CSV.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "csv-set-separator",
        doc: "Say what parts the fields of the current CSV buffer: `comma`, `semicolon`, `tab`, `bar` or `none`.\n\nIt holds for this buffer alone, until the buffer is killed, over what the file's extension and its first rows say. It changes what is drawn, never the text.",
        args: ArgSpec::Listed {
            list: SEPARATORS_LIST,
            prompt: "Separator: ",
            history: "csv-separator",
        },
        reach: Reach::Look,
        run: set_separator,
        state: None,
    },
    Command {
        name: "csv-toggle-header",
        doc: "Say that the first row of the current CSV buffer does not name the columns, or that it does again.\n\nIt holds for this buffer alone, until the buffer is killed.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: toggle_header,
        state: None,
    },
];

fn set_separator(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = ctx.answer().unwrap_or_default();
    let separator = Separator::named(name);
    if separator.is_none() && name != NONE {
        return Err(CommandError::new("No such separator"));
    }
    let said = format!("Separator: {name}");
    let id = ctx.editor.window().buffer();
    let buffer = ctx.editor.buffer_mut(id);
    if !buffer.is_some_and(|buffer| buffer.choose_separator(separator)) {
        return Err(CommandError::new(NOT_CSV));
    }
    ctx.editor.done(said);
    ctx.request_redraw();
    Ok(())
}

fn toggle_header(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let Some(header) = (ctx.editor.buffer_mut(id)).and_then(|buffer| {
        let header = !buffer.names_columns()?;
        buffer.set_column_names(header);
        Some(header)
    }) else {
        return Err(CommandError::new(NOT_CSV));
    };
    ctx.editor.done(if header {
        "The first row names the columns"
    } else {
        "The first row is a row like the others"
    });
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
