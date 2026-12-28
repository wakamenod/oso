//! A worker's report for the person (ADR 0352, section 10): `session-report-show` shows it in `*report: NAME*`, where
//! `RET` opens the file on the line and `g` compares the files again. The host writes the buffer and runs git.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state and asks the host.
//!
//! Each is `Person`: the buffer is withheld from agents, who read a report with `session_report_read`.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{RowAction, SessionRequest};

/// Key sequences and the commands they run in `*report: NAME*`.
pub const KEYS: &[(&str, &str)] = &[
    ("RET", "session-report-visit"),
    ("g", "session-report-refresh"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("q", "quit-window"),
    ("?", "describe-mode"),
];

/// The commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "session-report-show",
        doc: "Show the report of the session on this row of `*Spaces*` (`v`), or of the session whose buffer this is, in `*report: NAME*` (ADR 0352).\n\nA worker, a session that another session started, files it with a tool as its work ends, and its row says `report N` until you or its orchestrator have read it. First comes what oso saw itself: the commit, the files that differ from the landing branch, whether they changed since, and what oso knows of each command the report names. Then come the worker's own words, which oso did not check, and then the commands it ran. In the buffer, `RET` opens the file on the line and `g` compares the files again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show,
        state: None,
    },
    Command {
        name: "session-report-visit",
        doc: "In `*report: NAME*`, open the file on this line (`RET`).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: visit,
        state: None,
    },
    Command {
        name: "session-report-refresh",
        doc: "In `*report: NAME*`, show the session's last report and compare its files with those now (`g`).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: refresh,
        state: None,
    },
];

fn show(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::wake::here(ctx, RowAction::Report)
}

fn visit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_report(ctx)?;
    let line = ctx.editor.cursor_line();
    ctx.editor
        .request_session(SessionRequest::ReportVisit { line });
    Ok(())
}

fn refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_report(ctx)?;
    ctx.editor.request_session(SessionRequest::ReportRefresh);
    Ok(())
}

fn in_report(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    match ctx.editor.current().1.mode() {
        Mode::Report => Ok(()),
        _ => Err(CommandError::new("Not in a *report* buffer")),
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
    use oso_core::editor::{Editor, RowAction, SessionRequest};

    use crate::commands::registry;

    fn run(editor: &mut Editor, name: &str) -> Result<(), String> {
        let registry = registry();
        let id = registry.lookup(name).unwrap();
        let mut ctx = Ctx::invoked(editor, Invocation::default());
        (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })
    }

    #[test]
    fn a_row_shows_its_report_and_the_buffers_keys_ask_only_there() {
        let mut editor = Editor::default();
        for name in ["session-report-visit", "session-report-refresh"] {
            assert_eq!(
                run(&mut editor, name).unwrap_err(),
                "Not in a *report* buffer"
            );
        }
        assert!(run(&mut editor, "session-report-show").is_err());
        let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
        editor.show(list);
        run(&mut editor, "session-report-show").unwrap();
        let report = editor.add_internal_buffer("*report: a*", Mode::Report);
        editor.show(report);
        run(&mut editor, "session-report-visit").unwrap();
        run(&mut editor, "session-report-refresh").unwrap();
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::Row {
                    line: 0,
                    action: RowAction::Report
                },
                SessionRequest::ReportVisit { line: 0 },
                SessionRequest::ReportRefresh,
            ]
        );
    }
}
