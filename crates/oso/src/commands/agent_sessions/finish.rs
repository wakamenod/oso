//! A space's finish (ADR 0275, section 4): `space-finish` shows the plan of the space in front
//! in `*finish: SPACE*`, and the plan's own keys ask the person's one question (`x`, `y`) and
//! read it again (`g`). The host builds the plan on the worktree jobs' threads and carries it
//! out.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host.
//!
//! Every one is `Person`: a finish stops sessions and removes worktrees, and its plan fetches.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{SessionRequest, SpaceRequest};

/// Key sequences and the commands they run in `*finish: SPACE*`.
pub const KEYS: &[(&str, &str)] = &[
    ("x", "space-finish-go"),
    ("y", "space-finish-go"),
    ("g", "space-finish-refresh"),
    ("m", "space-finish-mark"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("q", "quit-window"),
];

/// The finish's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "space-finish",
        doc: "Show the plan of finishing the space in front, in `*finish: SPACE*`.

Each of its worktrees is a row: `x` where a removal would take it with no question (its branch landed, nothing uncommitted, nothing on this machine only), else kept, with why. Then its sessions, all archived, the busy ones named, and their buffers, and whether the space is closed. The main lines are fetched first if that is due. In the plan, `x` or `y` asks once and carries it out, `g` reads it again and `q` leaves with nothing done. A permanent space is not finished: `sessions-tidy` tidies its sessions.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_finish,
        state: None,
    },
    Command {
        name: "space-finish-go",
        doc: "In `*finish: SPACE*`, ask once, then carry out the plan (`x`, `y`).

On `y`, the space's sessions are stopped, the busy ones the question named too, and archived; the worktrees marked `x` are removed one by one, each one's checks run again, and one that changed is kept and said; then the space is closed. A session that holds a draft or runs a background shell is never stopped, and keeps the space open.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_finish_go,
        state: None,
    },
    Command {
        name: "space-finish-mark",
        doc: "In `*finish: SPACE*`, mark the worktree on this line removed, or kept (`m`).

A worktree marked `x` is kept; one kept only as its branch has not landed, or holds commits on no remote, is removed, its branch kept. A draft, unsaved changes, uncommitted files or a busy session keep a worktree whatever is marked. `g` reads the plan again, keeping the marks.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_finish_mark,
        state: None,
    },
    Command {
        name: "space-finish-refresh",
        doc: "In `*finish: SPACE*`, read the plan again (`g`).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_finish_refresh,
        state: None,
    },
];

fn ask(ctx: &mut Ctx<'_>, request: SpaceRequest) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::Spaces(request));
    Ok(())
}

/// Asks `request` of the plan, if the selected buffer is one.
fn in_plan(ctx: &mut Ctx<'_>, request: SpaceRequest) -> Result<(), CommandError> {
    if ctx.editor.current().1.mode() != Mode::SpaceFinish {
        return Err(CommandError::new("Not in a *finish* buffer"));
    }
    ask(ctx, request)
}

fn space_finish(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::Finish(None))
}

fn space_finish_go(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_plan(ctx, SpaceRequest::FinishGo)
}

fn space_finish_refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_plan(ctx, SpaceRequest::FinishRefresh)
}

fn space_finish_mark(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let line = ctx.editor.cursor_line();
    in_plan(ctx, SpaceRequest::FinishMark { line })
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{SessionRequest, SpaceRequest};

    use super::super::super::tests::editor;

    fn run(editor: &mut oso_core::editor::Editor, name: &str) -> Result<(), String> {
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        let mut ctx = Ctx::invoked(editor, Invocation::default());
        (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| e.to_string())
    }

    #[test]
    fn the_plan_s_keys_ask_the_host_only_in_a_plan() {
        let mut editor = editor("");
        assert_eq!(run(&mut editor, "space-finish"), Ok(()));
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::Spaces(SpaceRequest::Finish(None))]
        );
        assert!(run(&mut editor, "space-finish-go").is_err());
        assert!(editor.take_session_requests().is_empty());
        let plan = editor.add_internal_buffer("*finish: s*", Mode::SpaceFinish);
        editor.show(plan);
        for (name, request) in [
            ("space-finish-go", SpaceRequest::FinishGo),
            ("space-finish-refresh", SpaceRequest::FinishRefresh),
            ("space-finish-mark", SpaceRequest::FinishMark { line: 0 }),
        ] {
            assert_eq!(run(&mut editor, name), Ok(()));
            assert_eq!(
                editor.take_session_requests(),
                [SessionRequest::Spaces(request)]
            );
        }
    }
}
