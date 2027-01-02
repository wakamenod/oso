//! Commands that change text: typing, deleting and undoing (ADR 0030, ADR 0051,
//! ADR 0056, ADR 0058), and `electric-pair-mode`, which typing and `DEL` follow (ADR 0218).
//! With the region shown, typing replaces it and deleting a character deletes it
//! (`delete-selection-mode`, ADR 0074).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.
//!
//! Each makes one edit with one replacement per cursor of the selected window
//! (ADR 0007), through `Editor::apply_edits`, which moves the cursors and refuses
//! a read-only buffer; a typed closer first on its line then reindents that line
//! (ADR 0115). A bracket or quote typed in pairs goes through `Editor::type_paired`, whose
//! edit has two replacements at a wrapped region and none where a closer is stepped over,
//! and `DEL` between an empty pair replaces both. The dispatcher opens and closes the undo group around a command, so
//! one command is one undo step across all cursors. The line breaks are in `indent`.

use std::borrow::Cow;

use oso_core::buffer::{EditError, Replacement};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, OrgEdit};
use oso_core::motion::{self, Edge, WalkBudget};

use super::replace::refuse_secret;
use super::{MAX_INSERT, budget_left};

/// The most undo steps one command crosses (ADR 0058). The history is bounded in bytes, but it
/// can hold many small steps. They cross a slice a turn, the first in the command (ADR 0119).
pub const MAX_CROSSINGS: usize = 256;

/// The editing commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "self-insert-command",
        doc: "Insert the typed character at every cursor, N times, in place of the region if it shows.\n\nSingle characters typed in a row undo together, up to 20 of them. A count over 1, text of several characters, or an input method's commit, is an undo step of its own. A negative N signals an error.\n\nWith `electric-pair-mode` on, a bracket or quote typed once brings its closer, the cursor between; typed over a region it wraps the region; and a closer typed before one it brought steps over it.\n\nIn an Org buffer, at a fold, Org's check comes first (`org-fold-catch-invisible-edits`): the entry there shows, and the edit goes on or is refused until repeated.",
        args: ArgSpec::Key,
        reach: Reach::Person,
        run: self_insert_command,
        state: None,
    },
    Command {
        name: "insert",
        doc: "Insert text at every cursor, as one undo step.\n\nReads the text in a prompt; the agent channel gives it with the command (ADR 0085). A text that a secret was yanked into is refused unless the buffer counts as secret.",
        args: ArgSpec::Text {
            prompt: "Insert: ",
            history: "insert",
        },
        reach: Reach::Change,
        run: insert,
        state: None,
    },
    Command {
        name: "insert-full-width-space",
        doc: "Insert a full-width space (U+3000) at every cursor, N times.\n\n`SPC` inserts a half-width one, also with a Japanese input source. It undoes with the typing around it, as one typed character does. A negative N signals an error.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: insert_full_width_space,
        state: None,
    },
    Command {
        name: "delete-backward-char",
        doc: "Delete the N characters before every cursor (after it if N is negative), or the region if it shows.\n\nWith `electric-pair-mode` on and N of 1, a cursor between an empty pair, such as `()` or `\"\"`, deletes both. In Python and Haskell, with N of 1, a cursor in its line's indentation goes back to the level before. Characters are counted as in `forward-char`. A cursor with fewer than N characters before it deletes nothing and signals \"Beginning of buffer\"; other cursors still delete. So does one a count would read too much for, signaling \"Count too large\".\n\nIn an Org buffer, at a fold, Org's check comes first (`org-fold-catch-invisible-edits`): the entry there shows, and the edit goes on or is refused until repeated.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: delete_backward_char,
        state: None,
    },
    Command {
        name: "delete-char",
        doc: "Delete the N characters after every cursor (before it if N is negative), or the region if it shows.\n\nCharacters are counted as in `forward-char`. A cursor with fewer than N characters after it deletes nothing and signals \"End of buffer\"; other cursors still delete. So does one a count would read too much for, signaling \"Count too large\".\n\nIn an Org buffer, at a fold, Org's check comes first (`org-fold-catch-invisible-edits`): the entry there shows, and the edit goes on or is refused until repeated.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: delete_char,
        state: None,
    },
    Command {
        name: "tab-to-tab-stop",
        doc: "Insert spaces at every cursor, up to the next tab stop.\n\nTab stops are every `tab-width` cells. Each cursor goes to its own next stop. In a Makefile it inserts a TAB, and in CSV mode too where a tab parts the fields. `TAB` runs it in CSV mode, Markdown's fenced code, Fundamental mode, LaTeX, Dockerfiles, Justfiles, Swift, C, C++, Ruby, Bash and internal buffers; in Rust, TOML, CSS, JSON, HTML, JavaScript, TypeScript and Go it indents by mode, and in Markdown's lists, YAML and Python it cycles (`indent-for-tab-command`).",
        args: ArgSpec::None,
        reach: Reach::Change,
        run: tab_to_tab_stop,
        state: None,
    },
    Command {
        name: "undo",
        doc: "Undo the last N changes to the buffer (redo them if N is negative).\n\nThe cursors go back to where they were. With nothing more to undo, signal \"No further undo information\". After 256 changes, stop and signal \"Count too large\".\n\nA large change undoes a slice at a time, saying how far it is: keys wait meanwhile and run after, and `C-g` cancels it, leaving it as it was (ADR 0119).",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: undo,
        state: None,
    },
    Command {
        name: "undo-redo",
        doc: "Redo the last N undone changes (undo if N is negative).\n\nAny edit after an undo discards what could be redone (ADR 0030). With nothing more to redo, signal \"No further redo information\". A large change redoes a slice at a time, as `undo` does.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: undo_redo,
        state: None,
    },
    Command {
        name: "electric-pair-mode",
        doc: "Toggle typing brackets and quotes in pairs.\n\nA positive prefix argument turns it on, zero or a negative one off. While it is on, `(`, `[` and `{`, and the quotes the buffer's mode pairs, bring their closer, the cursor between; a closer typed before one it brought steps over it; `DEL` between an empty pair deletes both; and an opener typed over a region wraps it. It is on by default; `[editing] auto-pair` in the configuration sets it at start.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: electric_pair_mode,
        state: Some(electric_pair_on),
    },
];

/// Turns typing in pairs on or off as Emacs's minor modes read their argument: none toggles,
/// a positive one turns it on and zero or a negative one off. Says what it is now.
fn electric_pair_mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let now = super::minor_mode_on(args, ctx.editor.electric_pair());
    ctx.editor.set_electric_pair(now);
    ctx.editor
        .done(super::minor_mode_said("Electric-Pair", now));
    Ok(())
}

/// Whether typed brackets and quotes go in pairs, for a menu's `[x]` (ADR 0117).
fn electric_pair_on(editor: &Editor) -> bool {
    editor.electric_pair()
}

/// Inserts `text` at every cursor of the selected window, `count` times, in place of
/// the region if it shows. Asks for a redraw if that changes anything.
pub(super) fn insert_at_cursors(
    ctx: &mut Ctx<'_>,
    text: &str,
    count: isize,
) -> Result<(), CommandError> {
    let times = usize::try_from(count)
        .map_err(|_| CommandError::new(format!("Negative repetition argument {count}")))?;
    let window = ctx.editor.window();
    let (buffer, cursors) = (window.buffer(), window.selections.len());
    let too_much = text
        .len()
        .checked_mul(times)
        .and_then(|bytes| bytes.checked_mul(cursors))
        .is_none_or(|bytes| bytes > MAX_INSERT);
    if too_much {
        return Err(CommandError::new("Too much text to insert"));
    }
    if times == 0 {
        return Ok(());
    }
    let text = if times == 1 {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(text.repeat(times))
    };
    let replaces = window.selections.mark_active().is_active();
    let edits: Vec<Replacement<'_>> = window
        .selections
        .iter()
        .map(|selection| Replacement {
            range: if replaces {
                selection.range()
            } else {
                selection.cursor..selection.cursor
            },
            text: &text,
        })
        .collect();
    ctx.editor.apply_edits(buffer, &edits)?;
    ctx.request_redraw();
    Ok(())
}

fn insert(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let text = ctx.answer().unwrap_or_default().to_owned();
    if text.is_empty() {
        return Err(CommandError::new("No text to insert"));
    }
    refuse_secret(ctx.editor, ctx.answer_secret())?;
    insert_at_cursors(ctx, &text, 1)
}

pub(super) fn self_insert_command(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    if ctx.input().is_empty() {
        return Err(CommandError::new("No text to insert"));
    }
    org_check_edit(ctx, OrgEdit::Insert)?;
    let input = ctx.input();
    if !type_paired(ctx, input, args.count())? {
        type_text(ctx, input, args.count())?;
    }
    // A closer typed first on its line goes under its opener's line (ADR 0115), and the `/`
    // of an end tag's `</` under its element's line (ADR 0164).
    // In C# a `{` typed so goes under its statement (ADR 0390).
    match input {
        "}" | ")" | "]" | "/" => ctx.editor.indent_typed_closers()?,
        "{" => ctx.editor.indent_typed_opener()?,
        _ => {}
    }
    Ok(())
}

/// Types `text` as `electric-pair-mode` does (ADR 0218), if it is one character typed once
/// and pairing changes what it does at a cursor; else says `false`, having changed nothing.
fn type_paired(ctx: &mut Ctx<'_>, text: &str, count: isize) -> Result<bool, CommandError> {
    let mut chars = text.chars();
    let (Some(typed), None, 1) = (chars.next(), chars.next(), count) else {
        return Ok(false);
    };
    ctx.editor.allow_undo_join();
    let paired = ctx.editor.type_paired(typed)?;
    if paired {
        ctx.request_redraw();
    }
    Ok(paired)
}

/// Inserts `text` as typing does: a single character with a count under 2 asks to
/// join the typing before it, as Emacs does. Text of several characters stays out, or
/// a run of them would undo as one step.
fn type_text(ctx: &mut Ctx<'_>, text: &str, count: isize) -> Result<(), CommandError> {
    if count < 2 && text.chars().nth(1).is_none() {
        ctx.editor.allow_undo_join();
    }
    insert_at_cursors(ctx, text, count)
}

/// The space a Japanese input method types for `SPC`, which winit cannot deliver
/// (ADR 0069).
const FULL_WIDTH_SPACE: &str = "\u{3000}";

fn insert_full_width_space(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    type_text(ctx, FULL_WIDTH_SPACE, args.count())
}

/// Deletes `n` display clusters at every cursor of the selected window, after
/// it, or before it if `n` is negative; with `pairs` and an `n` of -1, a cursor between an
/// empty pair deletes both (ADR 0218), and one in a Python line's indentation goes back to the
/// level before (ADR 0347). A cursor that cannot pass them all
/// deletes nothing, as Emacs's `delete-char` does, and the first such cursor's
/// edge is reported after the others have deleted.
fn delete_clusters(ctx: &mut Ctx<'_>, n: isize, pairs: bool) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if let Some(reason) = buffer.read_only() {
        return Err(EditError::ReadOnly(reason).into());
    }
    // An empty region is no region here, as Emacs's `use-empty-active-region` has it.
    let set = &window.selections;
    if n.unsigned_abs() == 1
        && set.mark_active().is_active()
        && set.iter().any(|selection| !selection.range().is_empty())
    {
        return delete_regions(ctx);
    }
    let display = buffer.display();
    let len = motion::buffer_end(&display);
    let mut budget = WalkBudget::new();
    let mut edits = Vec::with_capacity(window.selections.len());
    let mut edge = None;
    let back = pairs && n == -1;
    let to_level = if back {
        ctx.editor.deletes_to_level()
    } else {
        Vec::new()
    };
    for (index, selection) in window.selections.iter().enumerate() {
        // Between an empty pair, `DEL` deletes both (ADR 0218).
        let pair = back.then(|| ctx.editor.empty_pair_at(selection.cursor));
        if let Some(range) = pair.flatten() {
            edits.push(Replacement { range, text: "" });
            continue;
        }
        if let Some(Some((range, text))) = to_level.get(index) {
            edits.push(Replacement {
                range: range.clone(),
                text,
            });
            continue;
        }
        let mut moved = *selection;
        // A cluster takes at least a byte, so a count past the buffer's edge
        // needs no walk there.
        let room = if n < 0 {
            selection.cursor
        } else {
            len - selection.cursor
        };
        let walked = if n.unsigned_abs() > room {
            Err(if n < 0 { Edge::Start } else { Edge::End })
        } else {
            motion::move_clusters(&display, &mut moved, n, &mut budget)
        };
        match walked {
            // Stopped short: it could not go all the way.
            Ok(()) if budget.is_spent() => {}
            Ok(()) if moved.cursor != selection.cursor => edits.push(Replacement {
                range: selection.cursor.min(moved.cursor)..selection.cursor.max(moved.cursor),
                text: "",
            }),
            Ok(()) => {}
            Err(hit) => {
                edge.get_or_insert(hit);
            }
        }
    }
    if !edits.is_empty() {
        let buffer = window.buffer();
        ctx.editor.apply_edits(buffer, &edits)?;
        ctx.request_redraw();
    }
    match edge {
        Some(edge) => Err(CommandError::new(edge.message())),
        None => budget_left(budget),
    }
}

/// Deletes the region at every cursor, as Emacs's `delete-active-region` does, with no
/// kill.
fn delete_regions(ctx: &mut Ctx<'_>) -> Result<(), CommandError> {
    let window = ctx.editor.window();
    let edits: Vec<Replacement<'_>> = window
        .selections
        .iter()
        .map(|selection| Replacement {
            range: selection.range(),
            text: "",
        })
        .collect();
    let buffer = window.buffer();
    ctx.editor.apply_edits(buffer, &edits)?;
    ctx.request_redraw();
    Ok(())
}

fn delete_backward_char(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    org_check_edit(ctx, OrgEdit::DeleteBackward)?;
    // Only `DEL` deletes a pair (ADR 0218), not `C-d` with a negative count.
    delete_clusters(ctx, args.count().saturating_neg(), true)
}

fn delete_char(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    org_check_edit(ctx, OrgEdit::Delete)?;
    delete_clusters(ctx, args.count(), false)
}

/// In an Org buffer, Org's check before an edit of `kind` at a fold (ADR 0228, step 10e): the
/// entry there shows first, and the edit goes on or is refused as Org's
/// `org-fold-catch-invisible-edits` decides with its default, `smart`. Nothing elsewhere.
pub(super) fn org_check_edit(ctx: &mut Ctx<'_>, kind: OrgEdit) -> Result<(), CommandError> {
    let checked = ctx.editor.org_check_edit(kind);
    if checked.is_err() {
        ctx.request_redraw();
    }
    checked.map_err(CommandError::new)
}

fn tab_to_tab_stop(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.tab_to_tab_stop()?;
    ctx.request_redraw();
    Ok(())
}

/// Begins undoing `n` steps, or redoing them if `n` is negative, stopping at the first that
/// fails, or signaling after [`MAX_CROSSINGS`]. What the first slice leaves goes on at the
/// host's next turns (ADR 0119); a count's error at a later step comes then.
fn cross(ctx: &mut Ctx<'_>, n: isize) -> Result<(), CommandError> {
    let steps = n.unsigned_abs().min(MAX_CROSSINGS).cast_signed();
    let before = ctx.editor.current().1.content_id();
    let begun = ctx
        .editor
        .begin_crossing(if n < 0 { -steps } else { steps });
    // What crossed, or goes on, is drawn; a first step that could not begin changed nothing.
    if ctx.editor.crossing().is_some() || ctx.editor.current().1.content_id() != before {
        ctx.request_redraw();
    }
    begun?;
    if n.unsigned_abs() > MAX_CROSSINGS {
        return Err(CommandError::new(motion::TOO_MUCH));
    }
    Ok(())
}

fn undo(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    cross(ctx, args.count())
}

fn undo_redo(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    cross(ctx, args.count().saturating_neg())
}
