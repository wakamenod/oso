//! Editing a listing's names, as Emacs's wdired (ADR 0134, "Editing names"): `C-x C-q` makes the
//! names, and links' targets, the only text that takes typing, `C-c C-c` renames and points the
//! links again, and `C-c C-k` or `C-c ESC` gives every one back.
//! While they are edited, the listing's own keys are these and `C-n`/`C-p`, which go to a
//! name; letters type.
//!
//! Must not depend on: winit, the GPU or `bindings`; the host says which names may change and
//! keeps the listing as typed meanwhile.
//!
//! Starting the editing is `Person`: what is typed then becomes renames once the person
//! finishes, so no agent starts it, and none acts in a listing being edited (the agent channel's
//! dispatch refuses it, as a plan being edited). Giving the names back changes no file: `Look`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::ListingRequest;

use super::{any_listing, listing};

/// What a listing command says while the listing's names are being edited.
pub(super) const EDITING: &str = "Editing names: C-c C-k aborts them";

/// The commands that edit names.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "dired-toggle-read-only",
        doc: "In a listing, edit the names of its files in place, as wdired does.\n\n\
              Only the names, and links' targets, take typing; marks and details stay as they \
              are. `C-c C-c` renames, `C-c C-k` or `C-c ESC` gives every name back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: edit_names,
        state: None,
    },
    Command {
        name: "wdired-abort-changes",
        doc: "In a listing whose names are being edited, give every name back and stop editing.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: abort,
        state: None,
    },
    Command {
        name: "wdired-finish-edit",
        doc: "In a listing whose names are being edited, rename the files as their names now say, and point again the links whose targets changed.\n\n\
              A new name may be a path into a directory below the listing's, made if missing; \
              `..`, an absolute path and an empty part are refused before anything runs. An \
              emptied name leaves its row as it was, and an emptied target points the link at \
              /dev/null, as in Emacs. Each file already at a new name is asked about. A file \
              whose buffer has unsaved edits stops it. The editing then ends, with no undo.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: finish,
        state: None,
    },
    Command {
        name: "wdired-exit",
        doc: "In a listing whose names are being edited, stop editing: if a name changed, ask whether to rename (y) or give the names back (n).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: exit,
        state: None,
    },
    Command {
        name: "wdired-rename-over-confirmed",
        doc: "Rename onto the file a question asked about, writing over it, as its `y` does.\n\nOnly the question runs it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: over_confirmed,
        state: None,
    },
    Command {
        name: "wdired-rename-over-refused",
        doc: "Leave the row a question asked about as it was, as its `n` does.\n\nOnly the question runs it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: over_refused,
        state: None,
    },
];

/// The key that starts editing, in a listing's own keymap.
pub const KEYS: &[(&str, &str)] = &[("C-x C-q", "dired-toggle-read-only")];

/// A listing's own keys while its names are being edited: the rest are the global ones, so
/// that letters type.
pub const EDITING_KEYS: &[(&str, &str)] = &[
    ("C-c C-c", "wdired-finish-edit"),
    ("C-x C-s", "wdired-finish-edit"),
    ("C-c C-k", "wdired-abort-changes"),
    ("C-c ESC", "wdired-abort-changes"),
    ("C-x C-q", "wdired-exit"),
    ("C-n", "dired-next-line"),
    ("<down>", "dired-next-line"),
    ("C-p", "dired-previous-line"),
    ("<up>", "dired-previous-line"),
];

fn edit_names(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = listing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::EditNames { buffer });
    ctx.request_redraw();
    Ok(())
}

/// The listing whose names are being edited in the selected window.
fn editing(ctx: &Ctx<'_>) -> Result<oso_core::buffer::BufferId, CommandError> {
    let buffer = any_listing(ctx)?;
    if !ctx.editor.listing_names_editing(buffer) {
        return Err(CommandError::new("Not editing names"));
    }
    Ok(buffer)
}

fn abort(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = editing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::AbortNames { buffer });
    ctx.request_redraw();
    Ok(())
}

fn finish(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = editing(ctx)?;
    ctx.editor
        .request_listing(ListingRequest::RenameNames { buffer });
    ctx.request_redraw();
    Ok(())
}

/// As Emacs's `wdired-exit`: with no change, back to the listing; with one, a question whose
/// `y` renames and `n` gives the names back.
fn exit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = editing(ctx)?;
    if ctx.editor.listing_names_edited(buffer).is_empty() {
        ctx.editor
            .request_listing(ListingRequest::LeaveNames { buffer });
    } else {
        let name = ctx.editor.current().1.name().to_owned();
        let question = format!("Buffer {name} modified; save changes?");
        (ctx.editor)
            .ask_with_no(question, "wdired-finish-edit", "wdired-abort-changes")
            .map_err(|error| CommandError::new(error.to_string()))?;
    }
    ctx.request_redraw();
    Ok(())
}

fn over_confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .request_listing(ListingRequest::NameOverwrite { yes: true });
    ctx.request_redraw();
    Ok(())
}

fn over_refused(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .request_listing(ListingRequest::NameOverwrite { yes: false });
    ctx.request_redraw();
    Ok(())
}
