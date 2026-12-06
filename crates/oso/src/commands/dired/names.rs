//! Editing a listing's names, as Emacs's wdired (ADR 0134, "Editing names"): `C-x C-q` makes the
//! names the only text that takes typing, and `C-c C-k` or `C-c ESC` gives every one back.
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
              Only the names take typing; marks, details and links' targets stay as they are. \
              `C-c C-k` or `C-c ESC` gives every name back.",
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
        name: "wdired-exit",
        doc: "In a listing whose names are being edited, stop editing if no name changed.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: exit,
        state: None,
    },
];

/// The key that starts editing, in a listing's own keymap.
pub const KEYS: &[(&str, &str)] = &[("C-x C-q", "dired-toggle-read-only")];

/// A listing's own keys while its names are being edited: the rest are the global ones, so
/// that letters type.
pub const EDITING_KEYS: &[(&str, &str)] = &[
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

fn exit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let buffer = editing(ctx)?;
    if !ctx.editor.listing_names_edited(buffer).is_empty() {
        return Err(CommandError::new("Names changed: C-c C-k aborts them"));
    }
    ctx.editor
        .request_listing(ListingRequest::LeaveNames { buffer });
    ctx.request_redraw();
    Ok(())
}
