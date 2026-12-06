//! Org mode's visibility commands (ADR 0228, step 10): `org-cycle` on `TAB`, `org-shifttab` on
//! `S-TAB` and `org-cycle-force-archived` on `C-c C-TAB`, as Org 9.8 runs them with its
//! defaults. The editor folds; a command reads its prefix and whether it follows itself.
//!
//! Must not depend on: `bindings`, threads or files; the host reads a large buffer's outline.
//!
//! `org-cycle` and `org-cycle-force-archived` are `Change`, as off a heading they indent;
//! `org-shifttab` only folds and shows, and is `Look`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Prefix, Reach};
use oso_core::editor::{OrgCall, OrgCommand, OrgDone, OrgPrefix};

/// Org's visibility commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "org-cycle",
        doc: "Fold, show the children of, or show all of the Org subtree at point, as Emacs's org-cycle does.\n\nOn a heading's line, each TAB in a row goes FOLDED, CHILDREN, SUBTREE; a subtree with no heading under it skips CHILDREN, and a TAB after another command starts from what shows. At the end of an empty heading, it changes the heading's level, and on an empty list item it moves the item in or out of its list, each TAB in a row to the next place, as org-cycle-level and org-cycle-item-indentation do. On the first or last line of a drawer or a block, it folds or shows that. On a plain list item's line, it cycles the item the same way, its child items as children. Elsewhere it runs indent-for-tab-command, which indents the line as org-indent-line does, or with a region shown the region as org-indent-region does. A subtree tagged ARCHIVE stays folded (org-cycle-force-archived opens it). With C-u, it cycles the whole buffer as S-TAB does; with C-u C-u, it gives the view at open, as #+STARTUP says, content if it says nothing; with C-u C-u C-u, it shows everything, drawers too; with a number N, it shows all of the subtree N levels up.",
        args: ArgSpec::Count,
        // Off a heading or an item it indents.
        reach: Reach::Change,
        run: cycle,
        state: None,
    },
    Command {
        name: "org-cycle-force-archived",
        doc: "Cycle the Org subtree at point as org-cycle does, opening it even if it is tagged ARCHIVE.",
        args: ArgSpec::Count,
        reach: Reach::Change,
        run: force_archived,
        state: None,
    },
    Command {
        name: "org-shifttab",
        doc: "Cycle the whole Org buffer through OVERVIEW, CONTENTS and SHOW ALL, as Emacs's org-shifttab does.\n\nThe overview shows the top headings, the contents every heading, SHOW ALL everything but the drawers. Each S-TAB in a row goes on; one after another command starts at the overview. With a number N, it shows the headings of level N and above. With C-u, it gives the view at open, as #+STARTUP says, content if it says nothing.",
        args: ArgSpec::Count,
        reach: Reach::Look,
        run: shifttab,
        state: None,
    },
];

fn cycle(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    run(ctx, args, OrgCommand::Cycle)
}

fn force_archived(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    run(ctx, args, OrgCommand::ForceArchived)
}

fn shifttab(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    run(ctx, args, OrgCommand::ShiftTab)
}

fn run(ctx: &mut Ctx<'_>, args: Args, command: OrgCommand) -> Result<(), CommandError> {
    let call = OrgCall {
        command,
        prefix: args.raw().map(prefix),
        repeated: ctx.repeats() > 0,
    };
    let done = ctx.editor.org_visibility(call).map_err(CommandError::new)?;
    if done == OrgDone::Indent {
        crate::commands::indent::tab(ctx.editor)?;
    }
    ctx.request_redraw();
    Ok(())
}

/// A prefix as Org reads it: `C-u`s apart from a number.
fn prefix(prefix: Prefix) -> OrgPrefix {
    match prefix {
        Prefix::Universal(n) => OrgPrefix::Universal(n),
        Prefix::Number(n) | Prefix::Closed(n) => OrgPrefix::Number(n),
        Prefix::Negative => OrgPrefix::Number(-1),
    }
}
