//! smerge-mode's commands (ADR 0335): turning the mode on and off, moving by conflict, keeping a
//! side and joining two conflicts, as Emacs's smerge-mode names them.
//!
//! Must not depend on: `bindings`, threads or the disk: a scan the mode asks for runs in the host.
//!
//! - They read the buffer's list of conflicts, never the text from its start, and leave out a
//!   conflict whose markers an edit broke.
//! - A keep acts on the conflict each cursor is in, once however many cursors are in it, as one
//!   edit, so one undo takes it back. Each such cursor goes to the start of what was kept.
//! - Nothing here runs git: after the last conflict, the echo area says how to stage the file.

use std::ops::Range;

use oso_core::buffer::{BufferId, Replacement};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::conflict::{self, Conflict, Keep};
use oso_core::rope::Rope;

/// What the echo area says once the last conflict is resolved: short enough for a narrow window.
pub(crate) const NONE_LEFT: &str = "No conflicts left: save, then s in the status stages it";

/// smerge-mode's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "smerge-mode",
        doc: "Turn smerge-mode on or off in this buffer: its conflicts tinted and its keys on \\[smerge-next].\n\n\
              It turns on by itself in a file with a whole conflict, and off once the last one is \
              resolved. With a positive argument, turn it on; with zero or a negative one, off.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: mode,
        state: None,
    },
    Command {
        name: "smerge-next",
        doc: "Move to the next conflict's upper marker, N times (to earlier ones if N is negative).",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: next,
        state: None,
    },
    Command {
        name: "smerge-prev",
        doc: "Move to this conflict's upper marker, or the one before, N times (to later ones if N is negative).",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: prev,
        state: None,
    },
    Command {
        name: "smerge-keep-upper",
        doc: "Keep the upper side of the conflict at point, the one git labels first.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: keep_upper,
        state: None,
    },
    Command {
        name: "smerge-keep-lower",
        doc: "Keep the lower side of the conflict at point, the one git labels last.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: keep_lower,
        state: None,
    },
    Command {
        name: "smerge-keep-base",
        doc: "Keep the base of the conflict at point, in a conflict git wrote with one.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: keep_base,
        state: None,
    },
    Command {
        name: "smerge-keep-all",
        doc: "Keep every side of the conflict at point, upper, base and lower, with no marker.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: keep_all,
        state: None,
    },
    Command {
        name: "smerge-keep-current",
        doc: "Keep the side of the conflict that point is on.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: keep_current,
        state: None,
    },
    Command {
        name: "smerge-combine-with-next",
        doc: "Join the conflict at point and the next one into one, the lines between them going into each side.",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: combine_with_next,
        state: None,
    },
];

fn mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let id = ctx.editor.window().buffer();
    let buffer = ctx
        .editor
        .buffer_mut(id)
        .ok_or(CommandError::new("No buffer"))?;
    let on = super::minor_mode_on(args, buffer.smerge());
    buffer.set_smerge(on);
    ctx.editor.echo(super::minor_mode_said("SMerge", on));
    ctx.request_redraw();
    Ok(())
}

fn next(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args.count())
}

fn prev(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    step(ctx, args.count().saturating_neg())
}

/// Moves every cursor `n` conflicts on, each from its own place; says when one ran out.
fn step(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current_mut();
    let (text, list) = (buffer.text().clone(), buffer.conflicts().to_vec());
    let update = window.selections.update(|selection| {
        let (to, all) = conflict::step(&text, &list, selection.cursor, n);
        if let Some(to) = to {
            selection.move_to(to);
        }
        if all { Ok(()) } else { Err(()) }
    });
    if update.changed {
        ctx.request_redraw();
    }
    match update.error {
        Some(()) if n >= 0 => Err(CommandError::new("No next conflict")),
        Some(()) => Err(CommandError::new("No previous conflict")),
        None => Ok(()),
    }
}

fn keep_upper(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    keep(ctx, Some(Keep::Upper))
}

fn keep_lower(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    keep(ctx, Some(Keep::Lower))
}

fn keep_base(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    keep(ctx, Some(Keep::Base))
}

fn keep_all(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    keep(ctx, Some(Keep::All))
}

fn keep_current(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    keep(ctx, None)
}

/// The conflicts the cursors are in, each once, in order, with the first cursor in each.
fn at_cursors(ctx: &Ctx<'_>, text: &Rope, list: &[Conflict]) -> Vec<(usize, usize)> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    for selection in ctx.editor.window().selections.iter() {
        if let Some(index) = conflict::at(text, list, selection.cursor)
            && found.last().is_none_or(|&(last, _)| last != index)
        {
            found.push((index, selection.cursor));
        }
    }
    found
}

/// Keeps `keep` of the conflict each cursor is in, or the side each cursor is on.
fn keep(ctx: &mut Ctx<'_>, keep: Option<Keep>) -> Result<(), CommandError> {
    let buffer = ctx.editor.current().1;
    let (text, list) = (buffer.text().clone(), buffer.conflicts().to_vec());
    let at = at_cursors(ctx, &text, &list);
    if at.is_empty() {
        return Err(CommandError::new("No conflict here"));
    }
    let mut edits: Vec<(Range<usize>, String)> = Vec::with_capacity(at.len());
    let mut sides: Vec<Keep> = Vec::with_capacity(at.len());
    for &(index, cursor) in &at {
        let found = &list[index];
        let side = match keep {
            Some(side) => side,
            None => conflict::side_at(&text, found, cursor)
                .ok_or(CommandError::new("Point is on a marker, not on a side"))?,
        };
        let written = conflict::kept(&text, found, side)
            .ok_or(CommandError::new("This conflict has no base"))?;
        edits.push((conflict::sides(&text, found).whole, written));
        sides.push(side);
    }
    let id = ctx.editor.window().buffer();
    replace(ctx, id, &edits)?;
    let side = match sides.as_slice() {
        [first, rest @ ..] if rest.iter().all(|side| side == first) => first.name(),
        _ => "sides the cursors were on",
    };
    say_left(ctx, id, side, edits.len());
    Ok(())
}

/// Replaces each range with its text as one edit, and puts each cursor that was in one at the
/// start of what replaced it.
fn replace(
    ctx: &mut Ctx<'_>,
    id: BufferId,
    edits: &[(Range<usize>, String)],
) -> Result<(), CommandError> {
    let replacements: Vec<Replacement<'_>> = (edits.iter())
        .map(|(range, text)| Replacement {
            range: range.clone(),
            text,
        })
        .collect();
    // Where each new text starts, the edits before it taken into account.
    let (mut removed, mut added) = (0, 0);
    let starts: Vec<Range<usize>> = (edits.iter())
        .map(|(range, text)| {
            let start = range.start - removed + added;
            removed += range.len();
            added += text.len();
            start..start + text.len()
        })
        .collect();
    // A cursor at the text's end is in a conflict that ends it.
    let end = ctx.editor.current().1.text().len();
    let before: Vec<Option<usize>> = (ctx.editor.window().selections.iter())
        .map(|selection| {
            (edits.iter()).position(|(range, _)| {
                range.contains(&selection.cursor)
                    || (selection.cursor == range.end && range.end == end)
            })
        })
        .collect();
    ctx.editor.apply_edits(id, &replacements)?;
    let window = ctx.editor.current_mut().0;
    if window.selections.len() == before.len() {
        let mut places = before.into_iter();
        window.selections.update(|selection| {
            if let Some(Some(index)) = places.next() {
                selection.move_to(starts[index].start);
            }
            Ok::<(), ()>(())
        });
    } else {
        // Cursors that met in one: each goes to the start of the text it ended after.
        window.selections.update(|selection| {
            if let Some(kept) = starts.iter().find(|kept| kept.end == selection.cursor) {
                selection.move_to(kept.start);
            }
            Ok::<(), ()>(())
        });
    }
    ctx.request_redraw();
    Ok(())
}

/// Says what was kept and how many conflicts are left, and that none is when none is.
fn say_left(ctx: &mut Ctx<'_>, id: BufferId, side: &str, resolved: usize) {
    let left = (ctx.editor.buffer_mut(id)).map_or(0, |buffer| buffer.prune_conflicts());
    let said = match (left, resolved) {
        (0, _) => NONE_LEFT.to_owned(),
        (1, 1) => format!("Kept the {side}; 1 conflict left"),
        (_, 1) => format!("Kept the {side}; {left} conflicts left"),
        (1, _) => format!("Kept the {side} of {resolved}; 1 conflict left"),
        (_, _) => format!("Kept the {side} of {resolved}; {left} conflicts left"),
    };
    ctx.editor.echo(said);
}

fn combine_with_next(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = ctx.editor.current().1;
    let (text, list) = (buffer.text().clone(), buffer.conflicts().to_vec());
    let at = at_cursors(ctx, &text, &list);
    if at.is_empty() {
        return Err(CommandError::new("No conflict here"));
    }
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut taken = None;
    for &(index, _) in &at {
        if taken.is_some_and(|taken| index <= taken) {
            continue;
        }
        let first = &list[index];
        let Some((next_index, next)) = (list.iter().enumerate().skip(index + 1))
            .find(|(_, found)| conflict::holds(&text, found))
        else {
            return Err(CommandError::new("No next conflict to combine with"));
        };
        let joined = conflict::combined(&text, first, next).ok_or(CommandError::new(
            "One of the two conflicts has a base and the other none",
        ))?;
        edits.push((first.upper..conflict::sides(&text, next).whole.end, joined));
        taken = Some(next_index);
    }
    let id = ctx.editor.window().buffer();
    replace(ctx, id, &edits)?;
    // The joined conflict is found again by the scan the edit asked for.
    if let Some(buffer) = ctx.editor.buffer_mut(id) {
        buffer.prune_conflicts();
        buffer.set_smerge(true);
    }
    ctx.editor.echo("Combined with the next conflict");
    Ok(())
}

#[cfg(test)]
mod tests;
