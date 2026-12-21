//! The float `claude` opens over the sessions of the directory it would start in (ADR 0333):
//! `RET` on a row starts a new session or shows the one picked, `TAB` marks a session, and `C-k`
//! archives the marked ones, else the selected one, the float staying open.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host, which opened the float and keeps what each row stands for.
//!
//! Every one is `Person`: a pick starts or resumes a session, and archiving changes the
//! sessions' record. The float is the host's prompt, which an agent cannot answer.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{PickAct, SessionRequest};

/// The command whose prompt the float is, and its history's name, which gives the float its
/// own keys and its edge's.
pub const PICK: &str = "session-pick";

/// The float's keys over completion's: `TAB` marks, as there is nothing to insert, and `C-k`
/// archives.
pub const KEYS: &[(&str, &str)] = &[
    ("TAB", "session-pick-mark"),
    ("C-k", "session-pick-archive"),
];

/// The float's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: PICK,
        doc: "Show the session picked in the float `claude` opens, or start a new one.

`claude` with no prefix argument opens the float where sessions not archived run in the directory it would start in: `+ New session` first, then those sessions, newest first. `RET` on `+ New session` starts one there, asking nothing more, as its row says when another runs there; on a session, it shows it, switching to its space, and resumes it if it stopped. Run otherwise, it does nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: pick,
        state: None,
    },
    Command {
        name: "session-pick-mark",
        doc: "In the float `claude` opens, mark the selected session, or unmark it, and go to the next row (`TAB`).

`C-k` then archives every session marked.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: mark,
        state: None,
    },
    Command {
        name: "session-pick-archive",
        doc: "In the float `claude` opens, archive the sessions marked, else the selected one (`C-k`), and stay in the float.

Archiving is `session-archive`'s: a session that runs goes on running and its buffer closes once it ends, and `A` under `Archived` in `*Spaces*` brings one back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: archive,
        state: None,
    },
];

fn pick(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(picked) = ctx.answer().filter(|picked| !picked.is_empty()) else {
        return Err(CommandError::new(
            "No session was offered: C-c a c offers them",
        ));
    };
    let picked = picked.to_owned();
    ctx.editor
        .request_session(SessionRequest::Pick(PickAct::Take(picked)));
    Ok(())
}

fn mark(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .request_session(SessionRequest::Pick(PickAct::Mark));
    Ok(())
}

fn archive(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .request_session(SessionRequest::Pick(PickAct::Archive));
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{Editor, PickAct, SessionRequest};

    fn run(editor: &mut Editor, name: &str, answer: Option<&str>) -> Result<(), String> {
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        let invocation = Invocation {
            answer,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        registry
            .execute(id, &mut ctx, Args::NONE)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn a_pick_asks_the_host_only_with_the_float_s_answer() {
        let mut editor = Editor::default();
        assert!(run(&mut editor, super::PICK, None).is_err());
        assert!(run(&mut editor, super::PICK, Some("")).is_err());
        assert!(editor.take_session_requests().is_empty());
        run(&mut editor, super::PICK, Some("Fix the parser")).unwrap();
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::Pick(PickAct::Take("Fix the parser".into()))]
        );
    }

    #[test]
    fn tab_and_c_k_ask_the_host_to_mark_and_to_archive() {
        let mut editor = Editor::default();
        run(&mut editor, "session-pick-mark", None).unwrap();
        run(&mut editor, "session-pick-archive", None).unwrap();
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::Pick(PickAct::Mark),
                SessionRequest::Pick(PickAct::Archive)
            ]
        );
    }
}
