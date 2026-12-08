//! The folding of a PDF's outline (ADR 0231, step 5d-2), as pdf-tools' outline buffer binds
//! Emacs's `outline-mode` commands: `TAB` shows or hides an entry's children, `d` and `s` hide
//! and show its subtree, `a` shows all, `Q` keeps the top levels, `u` goes up a level, `f` and
//! `b` to the next and previous entry of the same level, and `>` to the last entry shown.
//!
//! Must not depend on: the host, the view helper or `bindings`; a command sees only the
//! outline buffer's text and folds.
//!
//! - Every line is an entry, one level below the line of two fewer spaces of indent; what
//!   shows is read back from the buffer's folds, so nothing is kept beside it.
//! - Each command changes the folds in one refold of the whole buffer: one fold for each run
//!   of hidden lines, from the end of the line shown before it, behind `...`, Emacs's ellipsis.
//! - An outline longer than one and a half frames opens with only the top level shown, as
//!   pdf-tools' does; one built again after a revert drops its folds and does so again.

use std::ops::Range;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, CommandFn, Ctx, Reach};
use oso_core::editor::Editor;

mod shown;

/// What shows in place of the lines hidden after an entry, as `outline-mode` shows it.
const ELLIPSIS: &str = "...";

/// The spaces of indent for each level, as the outline buffer is laid out.
const INDENT: usize = 2;

/// An outline buffer's lines: each one's depth, from 0, and whether it shows.
struct Lines {
    depths: Vec<u8>,
    shown: Vec<bool>,
}

/// A folding command that takes nothing.
const fn folding(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach: Reach::Look,
        run,
        state: None,
    }
}

/// A folding command that takes a count.
const fn counted(name: &'static str, doc: &'static str, run: CommandFn) -> Command {
    Command {
        args: ArgSpec::Count,
        ..folding(name, doc, run)
    }
}

/// The outline's folding commands.
pub const COMMANDS: &[Command] = &[
    folding(
        "outline-toggle-children",
        "Hide the entries under the outline's entry at point if its children show, else show its children, with theirs hidden.",
        |ctx, _| change(ctx, shown::toggle_children),
    ),
    folding(
        "outline-hide-subtree",
        "Hide every entry under the outline's entry at point.",
        |ctx, _| change(ctx, shown::hide_subtree),
    ),
    folding(
        "outline-show-subtree",
        "Show every entry under the outline's entry at point.",
        |ctx, _| change(ctx, shown::show_subtree),
    ),
    folding(
        "outline-show-all",
        "Show every entry of the outline.",
        |ctx, _| change(ctx, |_, shown, _| shown.fill(true)),
    ),
    counted(
        "outline-hide-sublevels",
        "Show only the outline's entries of the top levels, down to the level of the entry at point.\n\nWith a numeric argument N, the top N levels.",
        hide_sublevels,
    ),
    counted(
        "pdf-outline-up-heading",
        "Move to the outline's entry the entry at point is under, and set the mark where point was.\n\nWith a numeric argument N, N levels up, or as many as there are.",
        |ctx, args| {
            let (_, lines, line) = in_outline(ctx)?;
            let up = shown::up_heading(&lines.depths, line, args.count());
            go(ctx, up.map_err(CommandError::new)?, true);
            Ok(())
        },
    ),
    counted(
        "outline-forward-same-level",
        "Move to the next entry of the outline at the level of the entry at point, under the same one.\n\nWith a numeric argument N, the Nth.",
        |ctx, args| same_level(ctx, args, true),
    ),
    counted(
        "outline-backward-same-level",
        "Move to the previous entry of the outline at the level of the entry at point, under the same one.\n\nWith a numeric argument N, the Nth.",
        |ctx, args| same_level(ctx, args, false),
    ),
    folding(
        "pdf-outline-end-of-buffer",
        "Move to the last entry of the outline that shows, and set the mark where point was.",
        |ctx, _| {
            let (_, lines, _) = in_outline(ctx)?;
            let last = lines.shown.iter().rposition(|&shows| shows).unwrap_or(0);
            go(ctx, last, true);
            Ok(())
        },
    ),
];

/// The outline buffer's lines as `buffer`'s text and folds hold them.
fn read(buffer: &Buffer) -> Lines {
    let display = buffer.display();
    let text = buffer.text();
    let mut lines = Lines {
        depths: Vec::new(),
        shown: Vec::new(),
    };
    for (row, line) in text.lines().enumerate() {
        let indent = line.bytes().take_while(|&byte| byte == b' ').count();
        lines
            .depths
            .push(u8::try_from(indent / INDENT).unwrap_or(u8::MAX));
        lines.shown.push(!display.is_folded(text.line_start(row)));
    }
    lines
}

/// Folds buffer `id` so that the lines `shown` says show, and only those.
fn show(editor: &mut Editor, id: BufferId, shown: &[bool]) {
    let Some(buffer) = editor.buffer(id) else {
        return;
    };
    let text = buffer.text();
    let folds: Vec<Range<usize>> = shown::hidden_runs(shown)
        .into_iter()
        .filter(|run| run.start > 0)
        .map(|run| text.line_end(run.start - 1)..text.line_end(run.end - 1))
        .collect();
    let len = text.len();
    editor.refold(id, 0..len, |_| false, &folds, ELLIPSIS);
}

/// The selected outline buffer, its lines, and the line of point; an error elsewhere.
fn in_outline(ctx: &Ctx<'_>) -> Result<(BufferId, Lines, usize), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::PdfOutline {
        return Err(CommandError::new("Not in a PDF's outline"));
    }
    let cursor = window.selections.primary().cursor;
    let line = buffer.text().offset_to_point(cursor).row;
    Ok((window.buffer(), read(buffer), line))
}

/// Changes which lines of the selected outline show by `act` on the line of point.
fn change(
    ctx: &mut Ctx<'_>,
    act: impl FnOnce(&[u8], &mut [bool], usize),
) -> Result<(), CommandError> {
    let (id, mut lines, line) = in_outline(ctx)?;
    act(&lines.depths, &mut lines.shown, line);
    show(ctx.editor, id, &lines.shown);
    ctx.request_redraw();
    Ok(())
}

/// `Q`: keeps the top N levels, or with no argument those down to the level of point's.
fn hide_sublevels(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let (_, lines, line) = in_outline(ctx)?;
    let levels = match args.prefix() {
        Some(levels) => levels,
        None => isize::from(lines.depths[line]) + 1,
    };
    let Ok(levels @ 1..) = usize::try_from(levels) else {
        return Err(CommandError::new(shown::NO_LEVEL));
    };
    change(ctx, |depths, shown, _| {
        shown::hide_sublevels(depths, shown, levels);
    })
}

/// `f` or `b`: as far as there are siblings, then says if there were too few.
fn same_level(ctx: &mut Ctx<'_>, args: Args, forward: bool) -> Result<(), CommandError> {
    let (_, lines, line) = in_outline(ctx)?;
    let (to, short) = shown::same_level(&lines.depths, line, args.count(), forward);
    go(ctx, to, false);
    short.map_or(Ok(()), |message| Err(CommandError::new(message)))
}

/// Moves point to the start of `line` of the selected buffer, as the only cursor, setting the
/// mark where it was first if `mark` and it moves.
fn go(ctx: &mut Ctx<'_>, line: usize, mark: bool) {
    let (window, buffer) = ctx.editor.current_mut();
    let to = buffer.text().line_start(line);
    let selections = &mut window.selections;
    selections.keep_primary();
    let from = selections.primary().cursor;
    let marked = mark && from != to;
    if marked {
        selections.push_primary_mark(from);
    }
    selections.move_primary(to);
    if marked {
        ctx.editor.message("Mark set");
    }
    ctx.editor.follow_cursor();
    ctx.request_redraw();
}

/// Shows only the top level of outline buffer `id` if it is longer than one and a half frames,
/// as pdf-tools' outline opens, and every line otherwise; the folds it had go.
#[cfg(any(unix, windows))]
pub(crate) fn fold_long(editor: &mut Editor, id: BufferId) {
    let Some(buffer) = editor.buffer(id) else {
        return;
    };
    let mut lines = read(buffer);
    let rows = editor.frame().size().rows;
    if 2 * lines.shown.len() > 3 * rows {
        shown::hide_sublevels(&lines.depths, &mut lines.shown, 1);
    } else {
        lines.shown.fill(true);
    }
    show(editor, id, &lines.shown);
}

/// Shows `line` of outline buffer `id`, as pdf-tools' `.` does before it goes there: the
/// children of each hidden entry above it.
#[cfg(any(unix, windows))]
pub(crate) fn open_to(editor: &mut Editor, id: BufferId, line: usize) {
    let Some(buffer) = editor.buffer(id) else {
        return;
    };
    let mut lines = read(buffer);
    if line < lines.shown.len() && !lines.shown[line] {
        shown::open_path(&lines.depths, &mut lines.shown, line);
        show(editor, id, &lines.shown);
    }
}

#[cfg(test)]
mod tests;
