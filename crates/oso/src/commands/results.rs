//! A list of search results' commands (ADR 0368): making one of a project's search, going to its
//! lines' places, searching again, and editing its lines.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state,
//! and the host runs the search and opens the files after it.
//!
//! Every one is `Person`: a list holds the text of a project's files, which the channel withholds,
//! and its lines open files.

use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Reach};
use oso_core::editor::{GiveBack, ResultsRequest};

/// What the echo area says as the editing begins.
const EDITING: &str = "Edit the lines; C-c C-c applies the changes, C-c C-k drops them";

/// Why a list being edited is not saved.
const NOT_SAVED: &str = "A list is no file: C-c C-c applies its changes";

/// Why `C-x C-q` stays in a list with changes.
const CHANGED: &str = "Lines were changed; C-c C-c applies the changes, C-c C-k drops them";

/// A command of a list, or of a prompt that makes one.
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
        "Close the prompt of a project's search, of a buffer's lines, of a language server's places, of the diagnostics or of a run's errors, and list what it finds in a buffer, *search: NAME*, in this window.\n\nM-s o in project-search's prompt and in consult-line's. The project, or the one file, is searched again, and each line found shows whole under its file's path, after its number. A file open with unsaved edits is searched as its buffer has it. A file that may hold secrets shows its lines' numbers and no text. The list is read-only; in it, n and p go by line, M-n and M-p by file, RET goes to a line's place, C-o shows it in another window, g searches again and q hides the list. A project has one list, and so has a file; its next one takes the place of it. In consult-line's prompt, with nothing typed, every line that is not empty is listed; a buffer with no file has no list, nor has a file that may hold secrets.\n\nThe references, definitions and implementations a language server found are listed by M-s o in their prompt, in *references: NAME* and so on: the places the input leaves, one line for several on it. The server is not asked again, so g says how to ask it. A place outside the server's root is listed, and a change to it is refused; those in files that may hold secrets are counted and left out.\n\nThe diagnostics of M-g d are listed the same way in *diagnostics: NAME*, and a run's errors and warnings in *errors: NAME*. Under each line stands what is said of it, the first line of each message; it takes no typing. A line that is empty, or past its file's end by now, is listed too, and cannot be edited there. The messages are those of when the list was made; g lists the diagnostics the servers report now, and for a run's errors says to run again.",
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
        "In a list of search results, search again for what it lists. A list of diagnostics shows those the servers report now. A language server's places and a run's errors are not listed again: ask the server, or run, again.\n\nThe list stays until the new one is found; the cursor then stays on its line, or on the one nearest to it in its file.",
        again,
    ),
    person(
        "search-results-edit",
        "In a list of search results, edit the found lines.\n\nOnly the lines' own text takes typing: a heading or a number does not, and no line is added, taken away or joined. A line cut short, one of a file that may hold secrets or is not UTF-8, and one holding a carriage return stay as they are. C-c C-r gives the lines in the region their text back, C-c C-u all of them, and C-c C-k all of them and ends the editing; C-x C-q ends it if nothing was changed. No file changes by typing here; C-c C-c applies the changes.",
        edit,
    ),
    person(
        "search-results-apply",
        "Put the lines changed in the list being edited into their files' buffers, save those, and go back to the list.\n\nThe files that are not open are opened, showing nowhere, before anything changes. A line's place is the one it was found at if its file is as it was; else it is where the line and the ones around it stand exactly once. A line that has no such place, or whose file may hold secrets, cannot be edited or leads out of the directory searched, is refused: with some refused and some not, a question comes first. Each buffer's changes are one undo step. A buffer that had unsaved changes before is not saved, nor is one whose file is gone or changed on disk. The list then says what became of each line and each file not saved; one refused keeps what was typed, to be mended and applied again. C-g stops it while the files open.",
        apply,
    ),
    person(
        "search-results-apply-confirm",
        "Apply those of a list's changes that can be applied, or take back those that can be, as the question before it asks.\n\nThe question search-results-apply and search-results-take-back open when some lines are refused runs it with y; it does nothing when no change waits.",
        |ctx, _| {
            ctx.editor.request_results(ResultsRequest::Confirm);
            Ok(())
        },
    ),
    person(
        "search-results-take-back",
        "Take back all that the last apply of this list changed, in every file, and save those the apply saved.\n\nA file edited since, or whose buffer was closed, stays as it is; if there are some of those, a question comes before anything changes, and the list then names them. C-z in one of the files does the same for it alone, and a redo there brings the change back. Making the list anew with g or M-s o forgets the apply.",
        |ctx, _| {
            (ctx.editor.request_taking_back()).map_err(CommandError::new)?;
            ctx.request_redraw();
            Ok(())
        },
    ),
    person(
        "search-results-abort",
        "Give every line of the list being edited its text back, and go back to the list.",
        |ctx, _| {
            (ctx.editor.leave_results_editing()).map_err(CommandError::new)?;
            ctx.editor.message("Changes dropped");
            ctx.request_redraw();
            Ok(())
        },
    ),
    person(
        "search-results-exit",
        "Go back to the list from editing it, if no line was changed.\n\nWith a line changed it stays, and says which keys end the editing.",
        exit,
    ),
    person(
        "search-results-give-back",
        "Give the changed lines the region touches their text back, or without a region those with a cursor, and go on editing.\n\nC-z takes it back.",
        |ctx, _| give_back(ctx, GiveBack::Region),
    ),
    person(
        "search-results-give-back-all",
        "Give every changed line its text back, and go on editing.\n\nC-z takes it back.",
        |ctx, _| give_back(ctx, GiveBack::All),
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

fn edit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.edit_results().map_err(CommandError::new)?;
    ctx.editor.message(EDITING);
    ctx.request_redraw();
    Ok(())
}

/// Refuses to save a list being edited, as it is no file and its changes go to none yet.
pub(super) fn not_an_edited_list(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    if ctx.editor.results_editing(ctx.editor.current().0.buffer()) {
        return Err(CommandError::new(NOT_SAVED));
    }
    Ok(())
}

fn apply(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let apply = (ctx.editor.results_to_apply().map_err(CommandError::new)?)
        .ok_or_else(|| CommandError::new("No line was changed"))?;
    ctx.editor.request_results(ResultsRequest::Apply(apply));
    ctx.request_redraw();
    Ok(())
}

fn exit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if ctx.editor.results_changed().map_err(CommandError::new)? > 0 {
        return Err(CommandError::new(CHANGED));
    }
    (ctx.editor.leave_results_editing()).map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn give_back(ctx: &mut Ctx<'_>, which: GiveBack) -> Result<(), CommandError> {
    let lines = (ctx.editor.give_back_results(which)).map_err(CommandError::new)?;
    let s = if lines == 1 { "" } else { "s" };
    ctx.editor.message(format!("Gave back {lines} line{s}"));
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
