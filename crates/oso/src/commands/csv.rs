//! The commands that say how the text of a CSV buffer is read in columns, move from field to field and
//! copy a column (ADR 0384).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state and
//! does not know its keys.

use std::sync::Arc;

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::csv::Separator;
use oso_core::editor::NoColumn;

/// The list `csv-set-separator` completes over, which the host gives the editor once.
pub const SEPARATORS_LIST: &str = "csv-separators";

/// The answer that reads the text as no table.
const NONE: &str = "none";

/// What a command says in a buffer that is not in CSV mode.
const NOT_CSV: &str = "This buffer is not in CSV mode";

/// What a command says where no separator is known.
const NO_COLUMNS: &str = "This buffer is read in no columns";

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
    Command {
        name: "csv-next-field",
        doc: "Move point to the next field of the current CSV buffer, N times (back if N is negative).\n\nFrom a row's last field it goes to the next row's first. It lands where the field's text starts, inside its quotes if it has any. Where the text is read in no columns it is `indent-for-tab-command`. Where tabs part the fields, `tab-to-tab-stop` types one.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: next_field,
        state: None,
    },
    Command {
        name: "csv-previous-field",
        doc: "Move point to the field before, N times (on if N is negative).\n\nFrom a row's first field it goes to the last of the row before. See `csv-next-field`.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_field,
        state: None,
    },
    Command {
        name: "csv-toggle-table",
        doc: "Show the text of the current CSV buffer as it is written, or its columns lined up again.\n\nLining them up changes only what shows, never the text, and its columns are then measured afresh. It needs lines that do not wrap: `toggle-truncate-lines` changes that.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: toggle_table,
        state: None,
    },
    Command {
        name: "csv-toggle-field",
        doc: "Show the whole of the field at point that is cut at its column's width, or cut it again.\n\nIt is cut again as point leaves it, too. Typing in a field that is cut opens it, and so does a search that finds something in what is hidden. At a field that is not cut, and with several cursors, it is `newline`, N times; `electric-newline-and-maybe-indent` breaks a line in any field.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: toggle_field,
        state: None,
    },
    Command {
        name: "csv-copy-column",
        doc: "Copy the values of the column at point to the kill ring and the clipboard, a line each.\n\nThey come without the quotes around them, and the column's name is left out where the first row names the columns. A row that does not reach the column gives none. It reads files of at most 4 MiB.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: copy_column,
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

fn next_field(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    match ctx.editor.move_by_fields(args.count()) {
        Some(all) => moved(ctx, args.count(), all),
        // No columns to move by: a memo, or a table being begun.
        None => {
            super::indent::tab(ctx.editor)?;
            ctx.request_redraw();
            Ok(())
        }
    }
}

fn previous_field(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let n = args.count().saturating_neg();
    match ctx.editor.move_by_fields(n) {
        Some(all) => moved(ctx, n, all),
        None => Err(CommandError::new(NO_COLUMNS)),
    }
}

/// Says that a cursor had no `n` fields to go, unless `all` had.
fn moved(ctx: &mut Ctx<'_>, n: isize, all: bool) -> Result<(), CommandError> {
    ctx.request_redraw();
    match (all, n < 0) {
        (true, _) => Ok(()),
        (false, false) => Err(CommandError::new("No field after this one")),
        (false, true) => Err(CommandError::new("No field before this one")),
    }
}

fn toggle_table(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let Some(buffer) = ctx.editor.buffer_mut(id) else {
        return Err(CommandError::new(NO_COLUMNS));
    };
    let table = !buffer.shows_table();
    if table && !buffer.can_show_table() {
        return Err(CommandError::new(match buffer.wraps() {
            true if buffer.columns().is_some() => "Long lines wrap here, and a table's do not",
            _ => NO_COLUMNS,
        }));
    }
    buffer.show_as_table(table);
    ctx.editor.done(match table {
        true => "The columns are lined up",
        false => "The text shows as it is written",
    });
    ctx.request_redraw();
    Ok(())
}

fn copy_column(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let (count, column) = ctx.editor.copy_column().map_err(|why| {
        CommandError::new(match why {
            NoColumn::NoField => "Point is in no field",
            NoColumn::TooLarge => "The file is too large to copy a column of",
            NoColumn::Empty => "The column has no values",
        })
    })?;
    let s = if count == 1 { "" } else { "s" };
    (ctx.editor).done(format!("Copied {count} value{s} of column {column}"));
    Ok(())
}

#[cfg(test)]
mod tests;

fn toggle_field(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    if !ctx.editor.toggle_field() {
        return super::indent::newline(ctx, args);
    }
    ctx.request_redraw();
    Ok(())
}
