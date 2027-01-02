//! The commands that say how the text of a CSV buffer is read in columns, move from field to field and
//! copy a column, and list its rows in another order or some of them (ADR 0384).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state and
//! does not know its keys.

use std::sync::Arc;

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::csv::Separator;
use oso_core::editor::{Editor, FieldError, ListFailed, NoColumn};

/// The list `csv-set-separator` completes over, which the host gives the editor once.
pub const SEPARATORS_LIST: &str = "csv-separators";

/// The answer that reads the text as no table.
const NONE: &str = "none";

/// What a command says in a buffer that is not in CSV mode.
const NOT_CSV: &str = "This buffer is not in CSV mode";

/// What a command says in a list of a table's rows, which is read as its table is.
const LISTED: &str = "A list is read as its table is: say so there, and then g here";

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
        name: "csv-edit-field",
        doc: "Edit the value of the field at point in a buffer of its own, without the quotes around it.\n\nThe buffer is `*Field: NAME COLUMN (LINE)*`. There `csv-field-exit` writes the value back and returns, `csv-field-save` writes it back and stays, and `csv-field-abort` drops it. On a field that is open already, it goes to its buffer. It refuses a field whose quote is never closed, one that holds bytes that are no text, and several cursors.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: edit_field,
        state: None,
    },
    Command {
        name: "csv-field-exit",
        doc: "Write the value back into its field, then return there and kill this buffer.\n\nThe field gets quotes around it if the value needs them or if it had them, and a value that did not change leaves it as it was. It refuses if the field changed in its table since it was read. Nothing is written to disk.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: field_exit,
        state: None,
    },
    Command {
        name: "csv-field-save",
        doc: "Write the value back into its field and stay in this buffer.\n\nNothing is written to disk: save the table's buffer for that.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: field_save,
        state: None,
    },
    Command {
        name: "csv-field-abort",
        doc: "Drop this field's buffer and return to its table, writing nothing back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: field_abort,
        state: None,
    },
    Command {
        name: "csv-sort",
        doc: "List the rows of the current CSV buffer by the column at point, from the lowest value up, in a read-only buffer of its own.\n\nThe file keeps its order. In the list, `*Table: NAME*`, it sorts by the column at point, by the same column again the other way round, and a third time not at all; rows that are equal keep the order of the columns sorted by before, two of them at most. A column of numbers goes by amount; any other as text, with the numbers in it by amount, so that `file2` comes before `file10`. Empty fields go last. It reads files of at most 64 MiB and sorts at most 4 million rows.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: sort,
        state: None,
    },
    Command {
        name: "csv-filter",
        doc: "List the rows of the current CSV buffer that have some words, in a read-only buffer of its own.\n\nAll the words must be in a row, in any order and any column, and `!word` leaves out the rows that have it. Small letters find capitals too. `COLUMN:word` looks in one column, by its name or as `#3` by its number, and `COLUMN=word` for the whole of its value; `COLUMN>100`, `>=`, `<` and `<=` go by amount. Quotes keep words with blanks together. In a list it leaves out more of its rows, and with no words all are back.",
        args: ArgSpec::Text {
            prompt: "Rows with: ",
            history: "csv-filter",
        },
        reach: Reach::Look,
        run: filter,
        state: None,
    },
    Command {
        name: "csv-list-visit",
        doc: "In a list of a table's rows, go to the row at point in its table.\n\nIt finds the row after edits to the table too, but not once the row itself changed.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: visit_row,
        state: None,
    },
    Command {
        name: "csv-list-again",
        doc: "In a list of a table's rows, read the table as it is now, and list its rows in the same order and by the same words.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: list_again,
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
    if ctx.editor.current().1.is_table_list() {
        return Err(CommandError::new(LISTED));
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
    if ctx.editor.current().1.is_table_list() {
        return Err(CommandError::new(LISTED));
    }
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

fn edit_field(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, Editor::edit_field)
}

fn field_exit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, |editor| editor.write_back_field(true))
}

fn field_save(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, |editor| editor.write_back_field(false))?;
    ctx.editor.message("Value written back into its field");
    Ok(())
}

fn field_abort(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ran(ctx, Editor::drop_field)
}

/// Runs `work`, and redraws once it did something.
fn ran(
    ctx: &mut Ctx<'_>,
    work: impl FnOnce(&mut Editor) -> Result<(), FieldError>,
) -> Result<(), CommandError> {
    work(ctx.editor).map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

fn sort(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    listed(ctx, Editor::sort_rows)
}

fn filter(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let words = ctx.answer().unwrap_or_default().to_owned();
    listed(ctx, |editor| editor.filter_rows(&words))
}

fn visit_row(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    listed(ctx, Editor::visit_row)
}

fn list_again(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    listed(ctx, Editor::list_rows_again)
}

/// Runs `work`, and redraws once it did something.
fn listed(
    ctx: &mut Ctx<'_>,
    work: impl FnOnce(&mut Editor) -> Result<(), ListFailed>,
) -> Result<(), CommandError> {
    work(ctx.editor).map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}
