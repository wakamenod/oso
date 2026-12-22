//! Diff mode's commands (ADR 0334): moves by hunk and by file, `diff-goto-source`, and `C-x C-q`,
//! which lets a diff take typing.
//!
//! Must not depend on: `bindings`, threads or files: the host looks for a hunk's file.
//!
//! - The moves are the core's motion by a diff's lines, each cursor on its own, and `Look`.
//! - `diff-goto-source` reads where the cursor's line comes from, then asks the host to look for
//!   its file under the diff's directory, then its project's root, and to visit the first that
//!   is there at the line. It opens a file, so it takes the person's key.

use std::path::{Path, PathBuf};

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::diff::{Side, Source, source_at};
use oso_core::editor::FirstVisit;
use oso_core::motion::{DiffMotion, WalkBudget, move_by_diff};

use super::budget_left;

/// Diff mode's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "diff-hunk-next",
        doc: "Move to the start of the next hunk of the diff, N times (to earlier ones if N is negative).",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: hunk_next,
        state: None,
    },
    Command {
        name: "diff-hunk-prev",
        doc: "Move to the start of this hunk, or of the one before, N times (to later ones if N is negative).",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: hunk_prev,
        state: None,
    },
    Command {
        name: "diff-file-next",
        doc: "Move to the start of the next file's header in the diff, N times (to earlier ones if N is negative).",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: file_next,
        state: None,
    },
    Command {
        name: "diff-file-prev",
        doc: "Move to the start of this file's header, or of the one before, N times (to later ones if N is negative).",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: file_prev,
        state: None,
    },
    Command {
        name: "diff-goto-source",
        doc: "Visit the file this line of the diff changes, at its line.\n\n\
              A removed line goes to the old file, any other to the new; with \\[universal-argument], \
              the other. The file is looked for under the diff's directory, then its project's \
              root, with git's `a/` or `b/` and then without; an absolute path, or one with `..`, \
              is taken as written. When none is there, the echo area says where it looked.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: goto_source,
        state: None,
    },
    Command {
        name: "diff-toggle-read-only",
        doc: "Let this diff take typing, or make it read-only again.\n\n\
              Taking typing, diff mode keeps its colours and only its \\[diff-hunk-next]-like keys \
              on Meta.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle_read_only,
        state: None,
    },
];

fn hunk_next(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, DiffMotion::Hunk, args.count())
}

fn hunk_prev(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, DiffMotion::Hunk, args.count().saturating_neg())
}

fn file_next(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, DiffMotion::File, args.count())
}

fn file_prev(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    move_cursors(ctx, DiffMotion::File, args.count().saturating_neg())
}

/// Moves every cursor `n` times by `motion`, from one budget. The first edge a cursor met is
/// said, once they have all moved.
fn move_cursors(ctx: &mut Ctx<'_>, motion: DiffMotion, n: isize) -> Result<(), CommandError> {
    let mut budget = WalkBudget::for_cursors(ctx.editor.window().selections.len());
    let (window, buffer) = ctx.editor.current_mut();
    let text = buffer.text().clone();
    let update = window
        .selections
        .update(|selection| move_by_diff(&text, selection, motion, n, &mut budget));
    if update.changed {
        ctx.request_redraw();
    }
    if let Some(edge) = update.error {
        return Err(CommandError::new(edge.message()));
    }
    budget_left(budget)
}

fn goto_source(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let other = matches!(args.raw(), Some(Prefix::Universal(_)));
    let id = ctx.editor.window().buffer();
    let buffer = ctx
        .editor
        .buffer(id)
        .ok_or(CommandError::new("No buffer"))?;
    if buffer.mode() != Mode::Diff {
        return Err(CommandError::new("Not a diff"));
    }
    let text = buffer.text();
    let cursor = ctx.editor.window().selections.primary().cursor;
    let point = text.offset_to_point(cursor);
    let column = text.offset_to_char(cursor) - text.offset_to_char(text.line_start(point.row));
    let source = source_at(text, point.row, column, other).map_err(CommandError::new)?;
    let directory = ctx.editor.default_directory(id);
    let root = buffer
        .project()
        .and_then(|project| ctx.editor.project(project))
        .map(|project| project.root().to_path_buf());
    let line = usize::try_from(source.line).unwrap_or(usize::MAX);
    let window = ctx.editor.window().id();
    ctx.editor.request_first_visit(FirstVisit {
        candidates: candidates(&source, &directory, root.as_deref()),
        line,
        column: source.column,
        missing: missing(&source, &directory, root.as_deref()),
        window,
    });
    Ok(())
}

/// The paths `source`'s file may be at, in order: under the diff's directory, then under the
/// root, each with git's `a/` or `b/` dropped, then as written, then with its first directory
/// dropped (`-p1`). An absolute path is the only one: ADR 0334 looks for it as written and nowhere
/// else (the author's choice).
fn candidates(source: &Source, directory: &Path, root: Option<&Path>) -> Vec<PathBuf> {
    let written = Path::new(&source.path);
    // By its root, not `is_absolute`: on Windows `/abs/x.c` names no drive, so it is not absolute
    // there, and would be looked for under `directory` too. The join gives it `directory`'s drive,
    // and leaves a path with its own drive, or any on Unix, as written.
    if written.has_root() {
        return vec![directory.join(written)];
    }
    let git = match source.side {
        Side::Old => source.path.strip_prefix("a/"),
        Side::New => source.path.strip_prefix("b/"),
    };
    let p1 = source
        .path
        .split_once('/')
        .map(|(_, rest)| rest)
        .filter(|rest| !rest.is_empty());
    let names: Vec<&Path> = (git.map(Path::new).into_iter())
        .chain([written])
        .chain(p1.map(Path::new))
        .collect();
    let mut paths: Vec<PathBuf> = Vec::new();
    for base in std::iter::once(directory).chain(root) {
        for name in &names {
            let path = base.join(name);
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    paths
}

/// What the echo area says when no candidate is there.
fn missing(source: &Source, directory: &Path, root: Option<&Path>) -> String {
    let path = &source.path;
    if Path::new(path).has_root() {
        return format!("No file {path}");
    }
    match root.filter(|root| *root != directory) {
        Some(root) => format!(
            "No file {path} in {} or {}",
            directory.display(),
            root.display()
        ),
        None => format!("No file {path} in {}", directory.display()),
    }
}

fn toggle_read_only(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let buffer = ctx
        .editor
        .buffer_mut(id)
        .ok_or(CommandError::new("No buffer"))?;
    if buffer.mode() != Mode::Diff {
        return Err(CommandError::new("Not a diff"));
    }
    let on = !buffer.diff_takes_typing();
    buffer.set_diff_takes_typing(on);
    ctx.editor.echo(if on {
        "Diff takes typing"
    } else {
        "Diff is read-only"
    });
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests;
