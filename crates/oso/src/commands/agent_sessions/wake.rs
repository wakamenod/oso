//! The person's say over wakes (ADR 0302, step 2b): `session-wake` gives a worker its own rule,
//! `session-wakes-toggle` turns an orchestrator's wakes off or back on. Each acts on the row
//! point is on in `*Spaces*`, or on the session whose buffer this is, and asks the host, which
//! knows which sessions are workers and which orchestrators.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host for the rest.
//!
//! - Both are `Person`: what wakes an agent's turn is the person's to choose, as the off switch
//!   in `config.toml` is (ADR 0302, section 6).
//! - The rule is read from the five the host lists at its start, by the names `WAKE_RULES`
//!   holds, as this layer cannot see the host's rules; the host checks the name again, and a
//!   test of its checks the names are its own.

use std::sync::Arc;

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, RowAction, SessionRequest};

/// The list `session-wake` completes over: the rules.
pub const WAKE_LIST: &str = "session-wake-rules";

/// The commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "session-wake",
        doc: "Give the session on this row of `*Spaces*`, or the session whose buffer this is, the rule by which its turn ends wake its space's orchestrator (ADR 0302).\n\n`end` wakes on each end, failed or not; `failure` only on a failed one, and keeps no other; `all` once every worker with `all` has ended; `quiet` wakes no one, but each end is listed in the next wake; `none` keeps nothing. A session given none follows `[sessions] wake` in `config.toml`, else `failure`. Only a worker of a space's orchestrator takes one; it is kept in the sessions record.",
        args: ArgSpec::Listed {
            list: WAKE_LIST,
            prompt: "Wake its orchestrator on:",
            history: "session-wake",
        },
        reach: Reach::Person,
        run: wake,
        state: None,
    },
    Command {
        name: "session-wakes-toggle",
        doc: "Turn off the wakes of the space's orchestrator on this row of `*Spaces*`, or whose buffer this is, or turn them back on (ADR 0302).\n\nWhile they are off, its workers' turn ends are not kept, a wake that waits is dropped, and its modeline says `wakes off`. Kept in the sessions record; `[sessions] wakes = false` in `config.toml` turns every orchestrator's off.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: wakes_toggle,
        state: None,
    },
];

/// The rules, by the names the host parses, each with what it does, in the order completion
/// offers them. A test in the host checks them against its own.
pub const WAKE_RULES: [(&str, &str); 5] = [
    ("end", "wake on each end"),
    ("failure", "wake on a failed end only"),
    ("all", "wake once every worker with all ended"),
    ("quiet", "list each end in the next wake"),
    ("none", "keep nothing"),
];

/// Gives `editor` the rules `session-wake` completes over, each with what it does.
pub fn list_rules(editor: &mut Editor) {
    let rows: Arc<[Candidate]> = (WAKE_RULES.iter())
        .map(|(name, said)| Candidate::new(*name, "", *said))
        .collect();
    editor.set_listed(WAKE_LIST, rows);
}

fn wake(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let answer = ctx.answer().map(str::trim);
    let (name, _) = (WAKE_RULES.iter())
        .find(|(name, _)| Some(*name) == answer)
        .ok_or_else(|| CommandError::new("No rule: end, failure, all, quiet or none"))?;
    here(ctx, RowAction::Wake(name))
}

fn wakes_toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    here(ctx, RowAction::WakesToggle)
}

/// Asks the host to do `action` to the session on point's row of `*Spaces*`, or whose buffer
/// this is.
pub(super) fn here(ctx: &mut Ctx<'_>, action: RowAction) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.mode() == Mode::Sessions {
        let line = ctx.editor.cursor_line();
        ctx.editor
            .request_session(SessionRequest::Row { line, action });
        return Ok(());
    }
    let buffer = super::mode::session_buffer(ctx)
        .map_err(|_| CommandError::new("Not in *Spaces* or a session's buffer"))?;
    ctx.editor
        .request_session(SessionRequest::OnBuffer(buffer, action));
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Buffer;
    use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
    use oso_core::editor::{Editor, RowAction, SessionRequest};

    use super::{WAKE_LIST, WAKE_RULES, list_rules};
    use crate::commands::registry;
    /// Runs `name`, as a prompt's `answer`, if any, gives it.
    fn run(editor: &mut Editor, name: &str, answer: Option<&str>) -> Result<(), String> {
        let registry = registry();
        let id = registry.lookup(name).unwrap();
        let invocation = Invocation {
            answer,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })
    }

    /// An editor showing a session's transcript, and its buffer.
    fn in_session() -> (Editor, oso_core::buffer::BufferId) {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", ""));
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        editor.set_hosts_session(host, true);
        (editor, host)
    }

    #[test]
    fn its_list_is_the_rules_in_order() {
        let mut editor = Editor::default();
        list_rules(&mut editor);
        let listed: Vec<String> = (editor.listed_candidates(WAKE_LIST).iter())
            .map(|candidate| candidate.text().to_owned())
            .collect();
        let every: Vec<&str> = WAKE_RULES.iter().map(|(name, _)| *name).collect();
        assert_eq!(listed, every);
    }

    #[test]
    fn in_a_sessions_buffer_each_asks_for_it() {
        let (mut editor, host) = in_session();
        assert_eq!(run(&mut editor, "session-wake", Some(" failure ")), Ok(()));
        assert_eq!(run(&mut editor, "session-wakes-toggle", None), Ok(()));
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::OnBuffer(host, RowAction::Wake("failure")),
                SessionRequest::OnBuffer(host, RowAction::WakesToggle),
            ]
        );
    }

    #[test]
    fn a_name_that_is_no_rule_or_no_session_asks_nothing() {
        let (mut editor, _) = in_session();
        assert!(run(&mut editor, "session-wake", Some("always")).is_err());
        assert!(run(&mut editor, "session-wake", None).is_err());
        let mut plain = Editor::with_buffer(Buffer::from_text("notes.md", ""));
        assert!(run(&mut plain, "session-wakes-toggle", None).is_err());
        assert_eq!(editor.take_session_requests(), []);
        assert_eq!(plain.take_session_requests(), []);
    }
}
