//! The directory editor's commands (ADR 0134), step 1a: listing a directory, moving between
//! its rows and directories, going to a row by its name, opening what a row names, refreshing,
//! ordering, hiding details, copying names and saying the main keys.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host, which lists directories on the lister's threads. A command whose request
//! opens a file, shows a buffer or writes the clipboard is `Person`: the host carries it out
//! after the command, where the agent channel's guards no longer see it (ADR 0085). What a row names is the
//! host's: a command says which lines it means, and the host reads its row table, never the
//! text.

use std::path::PathBuf;

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, ListingRequest};
use oso_core::selection::Selection;

/// The directory editor's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "dired",
        doc: "List a directory, as Emacs's dired does, its path read with completion over directories.\n\nThe listing shows every entry but backups ending in `~`, directories first, each with its mode, size, time and name. In it, `RET` opens the row at point, `^` goes up and `g` lists it again. Listing runs nothing and opens no file.",
        args: ArgSpec::Directory {
            prompt: "Dired (directory):",
            history: "file",
        },
        reach: Reach::Person,
        run: dired,
        state: None,
    },
    Command {
        name: "dired-jump",
        doc: "List the directory of the buffer's file, with point on the file.\n\nIn a listing, it goes up to the directory above, as `^` does. A buffer with no file lists the directory it stands in: a terminal's, a session's, a git status's root, else the one it was made in.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: dired_jump,
        state: None,
    },
    Command {
        name: "dired-find-file",
        doc: "In a listing, open what the row at point names: a file in this window, as `C-x C-f` opens it, or a directory in place of the listing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: find_file,
        state: None,
    },
    Command {
        name: "dired-find-file-other-window",
        doc: "In a listing, open what the row at point names in another window, splitting the frame if it has one window.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: find_file_other_window,
        state: None,
    },
    Command {
        name: "dired-display-file",
        doc: "In a listing, show what the row at point names in another window, splitting the frame if it has one window, and stay in the listing.\n\nA file opens as `o` opens it, and a directory, `.` and `..` among them, as a listing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: display_file,
        state: None,
    },
    Command {
        name: "browse-url-of-dired-file",
        doc: "In a listing, show the HTML file the row at point names in oso's browser, in the other window.\n\n\
              Only a regular `.html`, `.htm` or `.xhtml` file, a link followed to where it \
              leads, and none that may hold secrets. The page runs no script, loads nothing \
              else from the disk or the network, opens no window or download, and is withheld \
              from agents.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: browse_file,
        state: None,
    },
    Command {
        name: "dired-up-directory",
        doc: "In a listing, list the directory above in its place, with point on the one left.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: up_directory,
        state: None,
    },
    Command {
        name: "dired-goto-file",
        doc: "In a listing, move point to the name of the row of a file read in the prompt, which starts at the listing's directory.\n\nThe mark is set where point was first, as Emacs's dired does. A path that is not an entry of the directory listed, as one in a directory below, leaves point where it is.",
        args: ArgSpec::File {
            prompt: "Goto file:",
            history: "file",
        },
        reach: Reach::Look,
        run: goto_file,
        state: None,
    },
    Command {
        name: "dired-next-line",
        doc: "In a listing, move down a row, or a count of rows, to the start of its name.\n\nWith Shift, as `S-<down>`, it selects, as `next-line` does.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_line,
        state: None,
    },
    Command {
        name: "dired-previous-line",
        doc: "In a listing, move up a row, or a count of rows, to the start of its name.\n\nFrom the first row it goes up onto the header, the directory's path, to its start, and stops at the buffer's start, as dired moves by lines. With Shift, as `S-<up>`, it selects, as `previous-line` does.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: previous_line,
        state: None,
    },
    Command {
        name: "dired-next-dirline",
        doc: "In a listing, move down to the next directory's row, or a count of them, to the start of its name.\n\n`.` and `..` are directories; a link to one is not. With no such row, point stays and it says so.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_dirline,
        state: None,
    },
    Command {
        name: "dired-prev-dirline",
        doc: "In a listing, move up to the previous directory's row, or a count of them, to the start of its name.\n\n`.` and `..` are directories; a link to one is not. With no such row, point stays and it says so.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: prev_dirline,
        state: None,
    },
    Command {
        name: "dired-summary",
        doc: "In a listing, say its main keys in the echo area, as dired's `?` does.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: summary,
        state: None,
    },
    Command {
        name: "dired-revert",
        doc: "In a listing, list its directory again (`g`), keeping point on the same name.\n\nA shown listing is also listed again within a second of its directory changing.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: revert,
        state: None,
    },
    Command {
        name: "dired-copy-filename-as-kill",
        doc: "In a listing, copy the names of the rows at the cursors to the kill ring and the clipboard, separated by spaces.\n\nWith a prefix argument of 0, their absolute paths. On the header, the directory's path, it copies the directory's absolute path, as dired does.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: copy_filename_as_kill,
        state: None,
    },
    Command {
        name: "dired-hide-details-mode",
        doc: "In a listing, show its rows with their mode, owner, size and time, or with their names only.\n\nThe listings it moves to keep the choice.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: hide_details,
        state: None,
    },
    Command {
        name: "dired-sort-toggle",
        doc: "In a listing, order its rows by time, newest first, or back to by name.\n\n\
              It adds a `t` to the listing's `ls` switches, or takes every `t` away. With a \
              prefix argument, it reads the switches instead: oso honours `-t`, `-S`, `-X`, \
              `-v`, `-r` and `--group-directories-first`, accepts `-a`, `-B`, `-h` and `-l` \
              with no effect, and refuses any other. Each listing keeps its own.",
        args: ArgSpec::TextOnPrefix {
            prompt: "ls switches: ",
            history: "dired-switches",
        },
        reach: Reach::Look,
        run: sort_toggle,
        state: None,
    },
];

/// The default keys of a listing, from the commands above.
pub const KEYS: &[(&str, &str)] = &[
    ("RET", "dired-find-file"),
    ("f", "dired-find-file"),
    ("e", "dired-find-file"),
    ("o", "dired-find-file-other-window"),
    ("C-o", "dired-display-file"),
    ("W", "browse-url-of-dired-file"),
    ("^", "dired-up-directory"),
    ("j", "dired-goto-file"),
    ("n", "dired-next-line"),
    ("SPC", "dired-next-line"),
    ("p", "dired-previous-line"),
    // dired remaps `next-line` and `previous-line`, so their keys go to the names too.
    ("C-n", "dired-next-line"),
    ("<down>", "dired-next-line"),
    ("C-p", "dired-previous-line"),
    ("<up>", "dired-previous-line"),
    (">", "dired-next-dirline"),
    ("<", "dired-prev-dirline"),
    ("?", "dired-summary"),
    ("g", "dired-revert"),
    ("w", "dired-copy-filename-as-kill"),
    ("(", "dired-hide-details-mode"),
    ("s", "dired-sort-toggle"),
    ("q", "quit-window"),
    // Digits are a prefix argument, as in dired, so that `0 w` copies absolute paths.
    ("0", "digit-argument"),
    ("1", "digit-argument"),
    ("2", "digit-argument"),
    ("3", "digit-argument"),
    ("4", "digit-argument"),
    ("5", "digit-argument"),
    ("6", "digit-argument"),
    ("7", "digit-argument"),
    ("8", "digit-argument"),
    ("9", "digit-argument"),
    ("-", "negative-argument"),
];

/// The listing buffer the selected window shows, or why the command means nothing here: no
/// listing, or one whose names are being edited, which only the editing's own keys act on.
pub(super) fn listing(ctx: &Ctx<'_>) -> Result<oso_core::buffer::BufferId, CommandError> {
    let buffer = any_listing(ctx)?;
    if ctx.editor.listing_names_editing(buffer) {
        return Err(CommandError::new(names::EDITING));
    }
    Ok(buffer)
}

/// The listing buffer the selected window shows, its names being edited or not.
pub(super) fn any_listing(ctx: &Ctx<'_>) -> Result<oso_core::buffer::BufferId, CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::Directory || ctx.editor.listing(window.buffer()).is_none() {
        return Err(CommandError::new("Not in a directory listing"));
    }
    Ok(window.buffer())
}

/// The buffer lines of the cursors of the selected window, in order, each once.
fn cursor_lines(ctx: &Ctx<'_>) -> Vec<usize> {
    let (window, buffer) = ctx.editor.current();
    let text = buffer.text();
    let mut lines: Vec<usize> = window
        .selections
        .iter()
        .map(|selection| text.offset_to_point(selection.cursor).row)
        .collect();
    lines.sort_unstable();
    lines.dedup();
    lines
}

fn dired(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let directory = PathBuf::from(ctx.answer().unwrap_or_default());
    ctx.editor.request_listing(ListingRequest::Open {
        directory,
        point: None,
    });
    ctx.request_redraw();
    Ok(())
}

fn dired_jump(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if let Ok(buffer) = listing(ctx) {
        ctx.editor.request_listing(ListingRequest::Up { buffer });
        return Ok(());
    }
    let request = match ctx.editor.current().1.path() {
        Some(path) => match (path.parent(), path.file_name()) {
            (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => ListingRequest::Open {
                directory: parent.to_path_buf(),
                point: Some(name.to_os_string()),
            },
            _ => ListingRequest::Open {
                directory: path.to_path_buf(),
                point: None,
            },
        },
        // A terminal's, a session's, `*scratch*`'s: where the buffer stands (ADR 0141).
        None => ListingRequest::Open {
            directory: ctx.editor.default_directory(ctx.editor.window().buffer()),
            point: None,
        },
    };
    ctx.editor.request_listing(request);
    ctx.request_redraw();
    Ok(())
}

/// The line of the primary cursor.
fn primary_line(ctx: &Ctx<'_>) -> usize {
    let (window, shown) = ctx.editor.current();
    shown
        .text()
        .offset_to_point(window.selections.primary().cursor)
        .row
}

/// Asks the host to open the row at the primary cursor.
fn visit(ctx: &mut Ctx<'_>, other_window: bool) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let line = primary_line(ctx);
    ctx.editor.request_listing(ListingRequest::Visit {
        buffer,
        line,
        other_window,
    });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host to show the row at the primary cursor in another window, as dired's `C-o`.
fn display_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let line = primary_line(ctx);
    ctx.editor
        .request_listing(ListingRequest::Display { buffer, line });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host to show the row at the primary cursor in oso's browser, as dired's `W`.
fn browse_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let line = primary_line(ctx);
    ctx.editor
        .request_listing(ListingRequest::Browse { buffer, line });
    ctx.request_redraw();
    Ok(())
}

fn find_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    visit(ctx, false)
}

fn find_file_other_window(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    visit(ctx, true)
}

fn up_directory(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor.request_listing(ListingRequest::Up { buffer });
    ctx.request_redraw();
    Ok(())
}

/// Sets the mark where the cursors are, as dired's `push-mark` does before it looks, and asks the
/// host to move them to the row that names the path read.
fn goto_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let path = PathBuf::from(ctx.answer().unwrap_or_default());
    ctx.editor.current_mut().0.selections.push_marks();
    ctx.editor.message("Mark set");
    ctx.editor
        .request_listing(ListingRequest::Goto { buffer, path });
    ctx.request_redraw();
    Ok(())
}

/// Moves every cursor `n` lines, to the start of the row's name, as dired's `dired-next-line`
/// moves by lines: up onto the header, to its start, and no further than the buffer's start;
/// down no further than the last row.
pub(super) fn move_rows(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    move_lines(ctx, n, false)
}

/// As [`move_rows`], but a cursor on the header stays there, as dired's `m` on a directory's
/// header line marks its files and leaves point on it.
pub(super) fn move_rows_off_header(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    move_lines(ctx, n, true)
}

fn move_lines(ctx: &mut Ctx<'_>, n: isize, header_stays: bool) -> Result<(), CommandError> {
    let buffer = any_listing(ctx)?;
    let Some(record) = ctx.editor.listing(buffer).cloned() else {
        return Ok(());
    };
    let (first, rows) = (record.header_lines, record.rows);
    if rows == 0 {
        return Ok(());
    }
    let last = first + rows - 1;
    let (window, shown) = ctx.editor.current_mut();
    let text = shown.text().clone();
    let update = window.selections.update(|selection: &mut Selection| {
        let row = text.offset_to_point(selection.cursor).row;
        if header_stays && row < first {
            return Ok(());
        }
        let line = row.saturating_add_signed(n).min(last);
        selection.cursor = record.name_start(&text, line);
        selection.goal = None;
        Ok::<(), ()>(())
    });
    if update.changed {
        ctx.request_redraw();
    }
    Ok(())
}

fn next_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    // To the name, its editing too, as wdired's `wdired-next-line`.
    any_listing(ctx)?;
    super::mark::shift_select(ctx);
    move_rows(ctx, args.count())
}

fn previous_line(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    any_listing(ctx)?;
    super::mark::shift_select(ctx);
    move_rows(ctx, args.count().saturating_neg())
}

/// Asks the host to move the cursors `count` directory rows, as only its rows say which are
/// directories: with the details hidden, the text has no mode to tell.
fn dirline(ctx: &mut Ctx<'_>, count: isize) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::Dirline { buffer, count });
    ctx.request_redraw();
    Ok(())
}

fn next_dirline(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    dirline(ctx, args.count())
}

fn prev_dirline(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    dirline(ctx, args.count().saturating_neg())
}

/// What `?` says: dired's summary, but `h-elp`, as oso has no `describe-mode` yet.
pub(super) const SUMMARY: &str =
    "d-elete, u-ndelete, x-punge, f-ind, o-ther window, R-ename, C-opy";

fn summary(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    listing(ctx)?;
    ctx.editor.message(SUMMARY);
    ctx.request_redraw();
    Ok(())
}

fn revert(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::Revert { buffer });
    Ok(())
}

fn copy_filename_as_kill(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let absolute = args.prefix() == Some(0);
    let lines = cursor_lines(ctx);
    ctx.editor.request_listing(ListingRequest::CopyNames {
        buffer,
        lines,
        absolute,
    });
    Ok(())
}

fn hide_details(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::ToggleDetails { buffer });
    Ok(())
}

fn sort_toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let request = match ctx.answer() {
        Some(switches) => ListingRequest::SetSwitches {
            buffer,
            switches: switches.to_owned(),
        },
        None => ListingRequest::ToggleSort { buffer },
    };
    ctx.editor.request_listing(request);
    Ok(())
}

/// The text `C-u s`'s prompt opens holding: the listing's switches, as dired's
/// `dired-sort-toggle-or-edit` offers `dired-actual-switches`.
pub(crate) fn prompt_text(editor: &Editor, name: &str) -> Option<String> {
    if name != "dired-sort-toggle" {
        return None;
    }
    let listing = editor.listing(editor.tiled().0.buffer())?;
    Some(listing.switches.clone()).filter(|switches| !switches.is_empty())
}

mod marks;
mod names;
mod ops;

pub use marks::{COMMANDS as MARK_COMMANDS, KEYS as MARK_KEYS};
pub use names::{COMMANDS as NAME_COMMANDS, EDITING_KEYS, KEYS as NAME_KEYS};
pub use ops::{COMMANDS as OPERATION_COMMANDS, KEYS as OPERATION_KEYS};

#[cfg(test)]
mod tests;
