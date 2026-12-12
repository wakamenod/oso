//! Deleting closed spaces (ADR 0275, section 7): `space-delete` shows the plan of deleting a
//! closed space in `*delete: spaces*`, `spaces-delete-closed` of those closed long ago, and the plan's own keys ask the person's one question
//! (`x`, `y`). The host reads the plan and moves each space's directory aside on a thread apart.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host.
//!
//! Every one is `Person`: a deletion forgets a space and its sessions and moves its directory.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{SessionRequest, SpaceRequest};

use super::ARCHIVED_LIST;

/// Key sequences and the commands they run in `*delete: spaces*`.
pub const KEYS: &[(&str, &str)] = &[
    ("x", "space-delete-go"),
    ("y", "space-delete-go"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("q", "quit-window"),
];

/// The deletion's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "space-delete",
        doc: "Show the plan of deleting a closed space, read with completion, in `*delete: spaces*` (`D` on its row of `*Spaces*`).

The plan names the space with its issue, how long it has been closed, whether `handoff.md` is in its directory, its instructions, and where its directory goes: into `.deleted` beside it, as `SLUG-YYYYMMDD`. In the plan, `x` or `y` asks once; `q` leaves with nothing done. A space still holding a worktree, or with a session not archived, is refused. oso never removes anything in `.deleted`: empty it yourself.",
        args: ArgSpec::Listed {
            list: ARCHIVED_LIST,
            prompt: "Delete space:",
            history: "space",
        },
        reach: Reach::Person,
        run: space_delete,
        state: None,
    },
    Command {
        name: "spaces-delete-closed",
        doc: "Show the plan of deleting every space closed 30 days ago or more, in `*delete: spaces*`; with a prefix argument, that many days.

Permanent spaces are never among them. A space still holding a worktree, or with a session not archived, is listed as kept, with why. In the plan, `x` or `y` asks once, then each space's directory moves into `.deleted` beside it, as `space-delete` does; `q` leaves with nothing done.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: spaces_delete_closed,
        state: None,
    },
    Command {
        name: "space-delete-go",
        doc: "In `*delete: spaces*`, ask once, then delete (`x`, `y`).

On `y`, each space's directory is checked again and moved into `.deleted` beside it, and its instructions copied there as `instructions.md`; then its record, its pull requests and its archived sessions' records are forgotten. Its conversations stay in Claude Code's own files. A new space never takes a deleted one's name.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_delete_go,
        state: None,
    },
];

fn space_delete(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    let name = match ctx.answer().map(str::trim) {
        Some(answer) if !answer.is_empty() => answer.to_owned(),
        _ => return Err(CommandError::new("No space")),
    };
    ctx.editor
        .request_session(SessionRequest::Spaces(SpaceRequest::Delete(name)));
    Ok(())
}

fn spaces_delete_closed(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    let days = (args.prefix())
        .map(u32::try_from)
        .transpose()
        .map_err(|_| CommandError::new("spaces-delete-closed takes a number of days, 0 or more"))?;
    ctx.editor
        .request_session(SessionRequest::Spaces(SpaceRequest::DeleteClosed(days)));
    Ok(())
}

fn space_delete_go(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.mode() != Mode::SpaceDelete {
        return Err(CommandError::new("Not in a *delete* buffer"));
    }
    ctx.editor
        .request_session(SessionRequest::Spaces(SpaceRequest::DeleteGo));
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{SessionRequest, SpaceRequest};

    use super::super::super::tests::editor;

    #[test]
    fn go_asks_the_host_only_in_a_plan() {
        let mut editor = editor("");
        let registry = crate::commands::registry();
        let id = registry.lookup("space-delete-go").unwrap();
        let run = |editor: &mut oso_core::editor::Editor| {
            let mut ctx = Ctx::invoked(editor, Invocation::default());
            registry.execute(id, &mut ctx, Args::NONE).is_ok()
        };
        assert!(!run(&mut editor));
        assert!(editor.take_session_requests().is_empty());
        let plan = editor.add_internal_buffer("*delete: spaces*", Mode::SpaceDelete);
        editor.show(plan);
        assert!(run(&mut editor));
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::Spaces(SpaceRequest::DeleteGo)]
        );
    }

    #[test]
    fn the_bulk_takes_its_days_from_the_prefix() {
        let mut editor = editor("");
        let registry = crate::commands::registry();
        let id = registry.lookup("spaces-delete-closed").unwrap();
        for (args, days) in [(Args::NONE, None), (Args::numeric(7), Some(7))] {
            let mut ctx = Ctx::invoked(&mut editor, Invocation::default());
            assert!(registry.execute(id, &mut ctx, args).is_ok());
            assert_eq!(
                editor.take_session_requests(),
                [SessionRequest::Spaces(SpaceRequest::DeleteClosed(days))]
            );
        }
        let mut ctx = Ctx::invoked(&mut editor, Invocation::default());
        assert!(registry.execute(id, &mut ctx, Args::numeric(-1)).is_err());
    }
}
