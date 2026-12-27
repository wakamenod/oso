//! A list of search results' commands (ADR 0368): making one of a project's search, going to its
//! lines' places, and searching again.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state,
//! and the host runs the search and opens the files after it.
//!
//! Every one is `Person`: a list holds the text of a project's files, which the channel withholds,
//! and its lines open files.

use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Reach};

/// A command of a list, or of the prompt that makes one.
const fn person(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach: Reach::Person,
        run,
        state: None,
    }
}

/// The commands of a list of search results.
pub const COMMANDS: &[Command] = &[
    person(
        "search-list-results",
        "Close the prompt of a project's search, and list what it finds in a buffer, *search: NAME*, in this window.\n\nM-s o in project-search's prompt. The project is searched again, and each line found shows whole under its file's path, after its number. A file open with unsaved edits is searched as its buffer has it. A file that may hold secrets shows its lines' numbers and no text. The list is read-only; in it, n and p go by line, M-n and M-p by file, RET goes to a line's place, C-o shows it in another window, g searches again and q hides the list. A project has one list, which its next one takes the place of.",
        list_results,
    ),
    person(
        "search-results-visit",
        "In a list of search results, go to the place of the line at point, or of the first line found in the file whose path it is.",
        visit,
    ),
    person(
        "search-results-show",
        "In a list of search results, show the place of the line at point in another window, splitting the frame if it has one window, and stay in the list.",
        show,
    ),
    person(
        "search-results-next-file",
        "In a list of search results, move to the first line found in the next file.\n\nWith a prefix argument N, the Nth file on.",
        |ctx, args| by_files(ctx, args.count()),
    ),
    person(
        "search-results-previous-file",
        "In a list of search results, move to the first line found in the file before.\n\nWith a prefix argument N, the Nth file back.",
        |ctx, args| by_files(ctx, args.count().saturating_neg()),
    ),
    person(
        "search-results-again",
        "In a list of search results, search again for what it lists.\n\nThe list stays until the new one is found; the cursor then stays on its line, or on the one nearest to it in its file.",
        again,
    ),
];

fn list_results(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .list_search_results()
        .map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn visit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let place = ctx.editor.result_at_cursor().map_err(CommandError::new)?;
    super::projects::go_to(ctx, place.path, place.line, place.column)
}

fn show(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.show_result().map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn by_files(ctx: &mut Ctx<'_>, count: isize) -> Result<(), CommandError> {
    ctx.editor
        .move_by_result_files(count)
        .map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn again(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .search_results_again()
        .map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
