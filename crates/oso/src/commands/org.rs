//! Org mode's tangle commands (ADR 0228, "Tangle: reach and the one-time question"):
//! `org-babel-tangle` writes an Org buffer's source blocks to the files they name, all of them,
//! with `C-u` the block at point, with `C-u C-u` the blocks of point's target; `org-tangle-forget`
//! forgets the yes the person gave an Org file's targets, so that its next tangle asks again.
//! The commands only ask: the host plans, asks, remembers and writes off the UI thread.
//!
//! Must not depend on: processes, files or `bindings`; a command asks the host through the
//! editor.
//!
//! Each is `Person`: a tangle writes any path the Org file names, oso's configuration directory
//! included, and which files may tangle unasked is the person's to change.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::editor::TangleRequest;
use oso_core::org::tangle::Scope;

/// The command `y` to the tangle's question runs.
pub const CONFIRMED: &str = "org-babel-tangle-confirmed";

/// The command the host's prompt over the remembered Org files runs with the one chosen.
pub const FORGET_ANSWER: &str = "org-tangle-forget-file";

/// That prompt keeps no history: its rows are the files themselves.
pub const FORGET_HISTORY: &str = "";

/// `*Tangle*`'s own keys, above the global ones in it.
pub const TANGLE_KEYS: &[(&str, &str)] = &[("RET", "org-tangle-visit")];

/// Org mode's tangle commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "org-babel-tangle",
        doc: "Write the Org buffer's source blocks to the files their :tangle names, as Emacs's org-babel-tangle does.\n\nWith C-u, only the block at point; with C-u C-u, the blocks that go to point's block's file. The first time a file tangles, and whenever the set of files it writes changes, oso lists them and asks; y writes them and remembers the set, kept in org/tangle-files under the state directory, n writes nothing. A block oso cannot tangle as Emacs would refuses the whole run, with its line, before anything is asked or written. A file that already holds what would be written is left as it is. *Tangle* lists what the latest run did. C-c C-v t.",
        args: ArgSpec::None,
        // It writes any path the Org file names, oso's configuration directory included.
        reach: Reach::Person,
        run: tangle,
        state: None,
    },
    Command {
        name: CONFIRMED,
        doc: "Write the targets org-babel-tangle asked about, as the person said yes.\n\nOnly org-babel-tangle's question runs it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: confirmed,
        state: None,
    },
    Command {
        name: "org-tangle-forget",
        doc: "Forget the yes given to an Org file's tangle targets, so that its next org-babel-tangle asks again.\n\nReads which, with the remembered Org files as its completion and the current buffer's file first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: forget_prompt,
        state: None,
    },
    Command {
        name: FORGET_ANSWER,
        doc: "Forget the Org file org-tangle-forget read: its next org-babel-tangle asks again.",
        args: ArgSpec::Text {
            prompt: "Forget tangle approval: ",
            history: FORGET_HISTORY,
        },
        reach: Reach::Person,
        run: forget,
        state: None,
    },
    Command {
        name: "org-tangle-visit",
        doc: "Visit the target of the row at point in *Tangle*.",
        args: ArgSpec::None,
        // *Tangle* is the person's, and its rows may name files withheld from agents.
        reach: Reach::Person,
        run: visit,
        state: None,
    },
];

/// The scope a prefix argument chooses, as Emacs's `org-babel-tangle` reads it: none for the
/// whole file, `C-u` for the block at `at`, `C-u C-u` or more for the blocks of its target.
fn scope(prefix: Option<Prefix>, at: usize) -> Scope {
    match prefix {
        None => Scope::File,
        Some(Prefix::Universal(n)) if n >= 16 => Scope::TargetOf(at),
        Some(_) => Scope::Block(at),
    }
}

fn tangle(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let (window, shown) = ctx.editor.current();
    if shown.mode() != Mode::Org {
        return Err(CommandError::new("Not an Org buffer"));
    }
    if shown.path().is_none() {
        return Err(CommandError::new(
            "The buffer visits no file, so its relative targets have no directory; save it first",
        ));
    }
    let buffer = window.buffer();
    let scope = scope(args.raw(), window.selections.primary().cursor);
    ctx.editor
        .request_tangle(TangleRequest::Tangle { buffer, scope });
    ctx.request_redraw();
    Ok(())
}

fn confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new(
            "Nothing was tangled: org-babel-tangle asks first",
        ));
    }
    ctx.editor.request_tangle(TangleRequest::Confirmed);
    ctx.request_redraw();
    Ok(())
}

fn forget_prompt(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_tangle(TangleRequest::ForgetPrompt);
    ctx.request_redraw();
    Ok(())
}

fn forget(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    match ctx.answer().map(str::trim) {
        Some(file) if !file.is_empty() => {
            let file = file.to_owned();
            ctx.editor.request_tangle(TangleRequest::Forget(file));
            ctx.request_redraw();
            Ok(())
        }
        _ => Err(CommandError::new("No Org file was read")),
    }
}

fn visit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let (window, shown) = ctx.editor.current();
    if shown.mode() != Mode::Tangle {
        return Err(CommandError::new("Not in *Tangle*"));
    }
    let buffer = window.buffer();
    let line = shown
        .text()
        .offset_to_point(window.selections.primary().cursor)
        .row;
    ctx.editor
        .request_tangle(TangleRequest::Visit { buffer, line });
    ctx.request_redraw();
    Ok(())
}

pub(crate) mod conceal;
pub(crate) mod fold;
pub(crate) mod heading;
pub(crate) mod indent_mode;
pub(crate) mod modern_mode;
#[cfg(test)]
mod tests;
