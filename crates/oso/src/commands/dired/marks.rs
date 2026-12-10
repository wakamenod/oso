//! A listing's marks (ADR 0134, step 1b): `m` marks the row at point and moves down, `u`
//! unmarks it and moves down, `DEL` moves up and unmarks, `U` unmarks every row and `t` toggles
//! every mark. With a count, that many rows; with the region shown, the rows it covers. `* /`
//! and `* @` mark the directories and the links, `% m` the names a regexp matches, and `M-}` and
//! `M-{` go to the marked rows. `d` flags a row for deletion with a `D`, and `M-DEL` takes one
//! kind of mark, or every mark, off every row.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command says which lines it means, and
//! the host, which keeps the names marked, changes them. Marks open, show and write nothing, so
//! these are `Look`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{ListingRequest, RowKind};
use oso_core::rope::Rope;
use oso_core::selection::Selection;

use super::{listing, move_rows, move_rows_off_header};

/// The mark commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "dired-mark",
        doc: "In a listing, mark the row at point and move down, or the next rows with a count, or the rows the region covers. On the header, the directory's path, it marks every row and point stays, as dired does on a directory's header line.\n\nA mark is a `*` before the row; `.` and `..` are never marked. Marks stay over a new listing of the directory.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: mark,
        state: None,
    },
    Command {
        name: "dired-unmark",
        doc: "In a listing, unmark the row at point and move down, or the next rows with a count, or the rows the region covers. On the header, the directory's path, it unmarks every row and point stays.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: unmark,
        state: None,
    },
    Command {
        name: "dired-unmark-backward",
        doc: "In a listing, move up a row and unmark it, or that many rows with a count.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: unmark_backward,
        state: None,
    },
    Command {
        name: "dired-unmark-all-marks",
        doc: "In a listing, unmark every row.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: unmark_all,
        state: None,
    },
    Command {
        name: "dired-toggle-marks",
        doc: "In a listing, mark every row that is not marked and unmark those that are.\n\n`.` and `..` are never marked.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: toggle_marks,
        state: None,
    },
    Command {
        name: "dired-flag-file-deletion",
        doc: "In a listing, flag the row at point for deletion and move down, or the next rows with a count, or the rows the region covers. On the header, the directory's path, it flags every row and point stays, as dired does.\n\nA flag is a `D` before the row, which `x` deletes. A marked row becomes flagged, and `m` marks a flagged one; `.` and `..` are never flagged.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: flag,
        state: None,
    },
    Command {
        name: "dired-unmark-all-files",
        doc: "In a listing, take a mark off every row: the character read, `*` or `D`, or every mark on `RET`.\n\nIt says how many it took off. Unlike Emacs, a prefix argument does not ask about each file.",
        args: ArgSpec::CountAndChar {
            prompt: "Remove marks (RET means all):",
        },
        reach: Reach::Look,
        run: unmark_all_files,
        state: None,
    },
    Command {
        name: "dired-mark-files-regexp",
        doc: "In a listing, mark every row whose name a regexp read in the prompt matches, or those in the region shown; with a prefix argument, unmark them.\n\nThe regexp is the `regex` crate's, as query-replace-regexp reads it, not Emacs's: `\\.md$` where Emacs has `\\.md\\'`. It ignores case unless it holds an uppercase letter. A flagged row that matches becomes marked; `.` and `..` are never marked. It says how many rows changed.",
        args: ArgSpec::Text {
            prompt: "Mark files (regexp):",
            history: "dired-regexp",
        },
        reach: Reach::Look,
        run: mark_files_regexp,
        state: None,
    },
    Command {
        name: "dired-mark-directories",
        doc: "In a listing, mark every directory's row, or those in the region shown; with a prefix argument, unmark them.\n\nA link to a directory is not one, and `.` and `..` are never marked. It says how many rows changed.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: mark_directories,
        state: None,
    },
    Command {
        name: "dired-mark-symlinks",
        doc: "In a listing, mark every link's row, or those in the region shown; with a prefix argument, unmark them.\n\nA link counts whatever it leads to, a broken one too. It says how many rows changed.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: mark_symlinks,
        state: None,
    },
    Command {
        name: "dired-next-marked-file",
        doc: "In a listing, move down to the next marked row, or a count of them, to the start of its name.\n\nPast the last, it goes on from the first row and says so. With none marked, point stays and it says so.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next_marked_file,
        state: None,
    },
    Command {
        name: "dired-prev-marked-file",
        doc: "In a listing, move up to the previous marked row, or a count of them, to the start of its name.\n\nPast the first, it goes on from the last row and says so. With none marked, point stays and it says so.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: prev_marked_file,
        state: None,
    },
];

/// The listing's keys for marks.
pub const KEYS: &[(&str, &str)] = &[
    ("m", "dired-mark"),
    ("u", "dired-unmark"),
    ("DEL", "dired-unmark-backward"),
    ("U", "dired-unmark-all-marks"),
    ("t", "dired-toggle-marks"),
    ("d", "dired-flag-file-deletion"),
    ("M-DEL", "dired-unmark-all-files"),
    ("% m", "dired-mark-files-regexp"),
    // The `*` prefix, as dired has it.
    ("* ?", "dired-unmark-all-files"),
    ("* %", "dired-mark-files-regexp"),
    ("* m", "dired-mark"),
    ("* u", "dired-unmark"),
    ("* DEL", "dired-unmark-backward"),
    ("* !", "dired-unmark-all-marks"),
    ("* t", "dired-toggle-marks"),
    ("* /", "dired-mark-directories"),
    ("* @", "dired-mark-symlinks"),
    ("* C-n", "dired-next-marked-file"),
    ("* C-p", "dired-prev-marked-file"),
    ("M-}", "dired-next-marked-file"),
    ("M-{", "dired-prev-marked-file"),
];

/// The lines a mark command means: those the region covers while it is shown, else `count`
/// rows from each cursor's, down, or up for a negative count. Whether the region gave them.
pub(super) fn marked_lines(ctx: &Ctx<'_>, count: isize) -> (Vec<usize>, bool) {
    lines_meant(ctx, count, false)
}

/// As [`marked_lines`], but a cursor on the header, with no region shown, means every row
/// whatever the count, as dired's `m`, `u` and `d` on a directory's header line act on all its
/// files (`dired-mark-subdir-files`); the host leaves out `.` and `..`.
fn lines_meant(ctx: &Ctx<'_>, count: isize, header_means_all: bool) -> (Vec<usize>, bool) {
    let (window, buffer) = ctx.editor.current();
    let text = buffer.text();
    let rows = (ctx.editor.listing(window.buffer()))
        .map(|record| record.header_lines..record.header_lines + record.rows)
        .filter(|_| header_means_all);
    let mut lines = Vec::new();
    let region = window.selections.mark_active().is_active();
    for selection in window.selections.iter() {
        let at = text.offset_to_point(selection.cursor).row;
        if let Some(rows) = rows.clone().filter(|rows| !region && at < rows.start) {
            lines.extend(rows);
            continue;
        }
        match selection.mark.filter(|_| region) {
            Some(mark) => {
                let (start, end) = (selection.cursor.min(mark), selection.cursor.max(mark));
                let first = text.offset_to_point(start).row;
                let last_point = text.offset_to_point(end);
                // A region that ends where a line starts does not cover that line.
                let last = if last_point.column == 0 && end > start {
                    last_point.row.saturating_sub(1)
                } else {
                    last_point.row
                };
                lines.extend(first..=last);
            }
            None => {
                let steps = count.unsigned_abs();
                lines.extend((0..steps).map(|step| {
                    if count < 0 {
                        at.saturating_sub(step)
                    } else {
                        at + step
                    }
                }));
            }
        }
    }
    lines.sort_unstable();
    lines.dedup();
    (lines, region)
}

/// Marks or unmarks the lines meant, then moves past them unless the region gave them. A
/// cursor on the header means every row and stays there.
fn set_marks(ctx: &mut Ctx<'_>, count: isize, on: bool) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let (lines, region) = lines_meant(ctx, count, true);
    ctx.editor
        .request_listing(ListingRequest::Mark { buffer, lines, on });
    if !region {
        move_rows_off_header(ctx, count)?;
    }
    ctx.request_redraw();
    Ok(())
}

fn mark(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    set_marks(ctx, args.count(), true)
}

fn unmark(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    set_marks(ctx, args.count(), false)
}

fn unmark_backward(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let count = args.count();
    move_rows(ctx, count.saturating_neg())?;
    let (lines, _) = marked_lines(ctx, 1);
    let lines = lines
        .into_iter()
        .flat_map(|line| (0..count.unsigned_abs()).map(move |step| line + step))
        .collect();
    ctx.editor.request_listing(ListingRequest::Mark {
        buffer,
        lines,
        on: false,
    });
    ctx.request_redraw();
    Ok(())
}

fn unmark_all(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::UnmarkAll { buffer, mark: None });
    Ok(())
}

/// Flags the lines meant for deletion, then moves past them unless the region gave them. A
/// cursor on the header means every row and stays there.
fn flag(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let count = args.count();
    let (lines, region) = lines_meant(ctx, count, true);
    ctx.editor
        .request_listing(ListingRequest::Flag { buffer, lines });
    if !region {
        move_rows_off_header(ctx, count)?;
    }
    ctx.request_redraw();
    Ok(())
}

/// Takes the mark read off every row; `RET`, which ends the prompt with nothing, takes every
/// mark, as dired's `M-DEL` does.
fn unmark_all_files(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let mark = ctx.char_answer().filter(|c| !matches!(c, '\r' | '\n'));
    ctx.editor
        .request_listing(ListingRequest::UnmarkAll { buffer, mark });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host to mark the rows whose names match the regexp read, or with a prefix argument
/// to unmark them: those in the region shown, else every row. The host compiles it.
fn mark_files_regexp(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let pattern = ctx.answer().unwrap_or_default().to_owned();
    let (lines, region) = marked_lines(ctx, 1);
    ctx.editor.request_listing(ListingRequest::MarkRegexp {
        buffer,
        pattern,
        lines: region.then_some(lines),
        on: args.raw().is_none(),
    });
    ctx.request_redraw();
    Ok(())
}

fn toggle_marks(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::ToggleMarks { buffer });
    Ok(())
}

/// Marks the rows of `kind`, or with a prefix argument unmarks them: those in the region shown,
/// else every row. Only the host's rows say which are of a kind.
fn mark_kind(ctx: &mut Ctx<'_>, args: Args, kind: RowKind) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let (lines, region) = marked_lines(ctx, 1);
    ctx.editor.request_listing(ListingRequest::MarkKind {
        buffer,
        kind,
        lines: region.then_some(lines),
        on: args.raw().is_none(),
    });
    ctx.request_redraw();
    Ok(())
}

fn mark_directories(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    mark_kind(ctx, args, RowKind::Directory)
}

fn mark_symlinks(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    mark_kind(ctx, args, RowKind::Link)
}

fn next_marked_file(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_to_marked(ctx, args.count())
}

fn prev_marked_file(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_to_marked(ctx, args.count().saturating_neg())
}

/// Whether the row at `line` of `text` is marked: its first character is a mark, as only a
/// row's can be.
fn row_marked(text: &Rope, line: usize) -> bool {
    if text.line_len(line) == 0 {
        return false;
    }
    let start = text.line_start(line);
    (text.chunks_in_range(start..start + 1).next())
        .and_then(|chunk| chunk.as_bytes().first().copied())
        .is_some_and(|byte| byte != b' ')
}

/// The line of the `n`th marked row (from 1) of `lines`, in their order.
fn nth_marked(text: &Rope, lines: impl Iterator<Item = usize>, n: usize) -> Option<usize> {
    lines.filter(|line| row_marked(text, *line)).nth(n - 1)
}

/// Moves each cursor to the `count`th marked row after its own, or before it for a negative
/// count, as dired's `M-}` and `M-{` do: if there are not so many, it counts again from the
/// first row (the last, going up) and says so. A row at whose start a cursor stands is after
/// it, as dired's search finds it there. A cursor with none stays; with none for any, it fails.
fn move_to_marked(ctx: &mut Ctx<'_>, count: isize) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    let Some(record) = ctx.editor.listing(buffer).cloned() else {
        return Ok(());
    };
    if record.rows == 0 {
        return Err(CommandError::new("No next marked file"));
    }
    let (first, last) = (record.header_lines, record.header_lines + record.rows - 1);
    let n = count.unsigned_abs();
    let (window, shown) = ctx.editor.current_mut();
    let text = shown.text().clone();
    let (mut found, mut wrapped) = (false, false);
    let update = window.selections.update(|selection: &mut Selection| {
        let point = text.offset_to_point(selection.cursor);
        let target = if n == 0 {
            (first..=last).contains(&point.row).then_some(point.row)
        } else if count > 0 {
            let from = if point.column == 0 {
                point.row
            } else {
                point.row + 1
            };
            nth_marked(&text, from.max(first)..=last, n).or_else(|| {
                let again = nth_marked(&text, first..=last, n);
                wrapped |= again.is_some();
                again
            })
        } else {
            nth_marked(&text, (first..point.row.min(last + 1)).rev(), n).or_else(|| {
                let again = nth_marked(&text, (first..=last).rev(), n);
                wrapped |= again.is_some();
                again
            })
        };
        if let Some(line) = target {
            found = true;
            selection.cursor = record.name_start(&text, line);
            selection.goal = None;
        }
        Ok::<(), ()>(())
    });
    if !found {
        return Err(CommandError::new("No next marked file"));
    }
    if wrapped {
        ctx.editor.message("(Wraparound for next marked file)");
    }
    if update.changed || wrapped {
        ctx.request_redraw();
    }
    Ok(())
}
