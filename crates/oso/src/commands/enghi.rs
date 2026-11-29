//! enghi, the client of the person's local wiki and GTD server (ADR 0191). The commands only
//! ask: the host calls enghi through curl and opens its pages on a thread of its own. Until
//! `[enghi] url` is set, they are hidden: `M-x` leaves them out and nothing of enghi runs.
//!
//! Must not depend on: processes or `bindings`; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{EnghiRequest, TaskListAct};

/// The names the host hides while `[enghi] url` is not set. enghi has no menu.
pub const HIDDEN: [&str; 14] = [
    "enghi-browse-gtd",
    "enghi-capture",
    "enghi-status",
    "enghi-task-list",
    "enghi-list-down",
    "enghi-list-up",
    "enghi-list-next",
    "enghi-list-previous",
    "enghi-list-reload",
    "enghi-list-someday",
    "enghi-list-done",
    "enghi-list-skip",
    "enghi-list-open-url",
    "enghi-list-open-page",
];

/// A task list's command: it asks the host for `act`, as each of the list's keys does.
const fn list_command(name: &'static str, doc: &'static str, act: Act) -> Command {
    Command {
        name,
        doc,
        args: ArgSpec::None,
        reach: Reach::Person,
        run: act,
        state: None,
    }
}

/// What a task list's command runs.
type Act = fn(&mut Ctx<'_>, Args) -> Result<(), CommandError>;

/// The most characters a capture takes: a line, never a pasted document.
pub const MAX_CAPTURE: usize = 1000;

/// enghi's commands. Each needs the person: it runs curl or the system's opener.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "enghi-status",
        doc: "Say whether enghi runs, and its version, in the echo area.\n\nAsks enghi at `[enghi] url`, which is only ever `http://127.0.0.1:PORT`, through curl.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: status,
        state: None,
    },
    Command {
        name: "enghi-browse-gtd",
        doc: "Open enghi's GTD top in the browser.\n\nOpens `http://127.0.0.1:PORT/gtd`, with the port of `[enghi] url`: the one `http` address oso opens.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: browse_gtd,
        state: None,
    },
    Command {
        name: "enghi-capture",
        doc: "Capture a line to enghi's Inbox, then have Claude tidy it in the background.\n\nThe line goes to enghi at once, through curl; capturing never waits for Claude. Then, unless `[enghi] tidy = false`, `claude -p` with `[enghi] tidy_model` (`haiku` unless set) is given the line alone, and turns it into a short title and a note, the line as typed kept at the note's end. The change carries the version the capture returned, so an item changed meanwhile is left alone. A line typed while a buffer that may hold secrets is shown is captured but not tidied, and one holding what was yanked from such a buffer is not sent.",
        args: ArgSpec::Text {
            prompt: "Capture: ",
            history: "enghi-capture",
        },
        reach: Reach::Person,
        run: capture,
        state: None,
    },
    list_command(
        "enghi-task-list",
        "Show enghi's GTD lists in a float, and act on their tasks with one key.\n\nOpens on the Inbox, or on Next when the Inbox is empty. `j` and `k` choose a row, `TAB` and `S-TAB` go through the lists, `g` asks for them again and `q` closes it. On a task, `m` moves it to Someday, `d` completes it, `S` skips this time of one that repeats; on a project, `d` completes it. `o` opens its own `https` address, `RET` its page of enghi's.",
        open,
    ),
    list_command(
        "enghi-list-down",
        "Choose the row below in enghi's task list.",
        down,
    ),
    list_command(
        "enghi-list-up",
        "Choose the row above in enghi's task list.",
        up,
    ),
    list_command(
        "enghi-list-next",
        "Show the next list in enghi's task list, the first after the last.",
        next_list,
    ),
    list_command(
        "enghi-list-previous",
        "Show the list before in enghi's task list, the last before the first.",
        previous_list,
    ),
    list_command(
        "enghi-list-reload",
        "Ask enghi for the lists of its task list again, keeping the row chosen.",
        reload,
    ),
    list_command(
        "enghi-list-someday",
        "Move the chosen task of enghi's task list to Someday.\n\nThe change carries the version the task was read at, so one changed meanwhile is left alone.",
        someday,
    ),
    list_command(
        "enghi-list-done",
        "Complete the chosen task or project of enghi's task list.\n\nA task that repeats gets its next time. A project's change carries the version it was read at.",
        done,
    ),
    list_command(
        "enghi-list-skip",
        "Skip this time of the chosen task of enghi's task list, which repeats.",
        skip,
    ),
    list_command(
        "enghi-list-open-url",
        "Open the chosen task's or project's own address in the browser, if it is `https`.",
        open_url,
    ),
    list_command(
        "enghi-list-open-page",
        "Open the chosen task's or project's page of enghi's in the browser.\n\nOpens `http://127.0.0.1:PORT/gtd/clarify/ID` or `/gtd/project/ID`, with the port of `[enghi] url`.",
        open_page,
    ),
];

fn status(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_enghi(EnghiRequest::Status);
    ctx.request_redraw();
    Ok(())
}

fn capture(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let text = ctx.answer().unwrap_or("").trim();
    if text.is_empty() {
        return Err(CommandError::new("Nothing to capture"));
    }
    // Neither enghi nor Claude gets what was yanked from a buffer that may hold secrets
    // (ADR 0191).
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "A capture holding what may be secret is not sent",
        ));
    }
    if text.chars().count() > MAX_CAPTURE {
        return Err(CommandError::new(format!(
            "A capture takes at most {MAX_CAPTURE} characters"
        )));
    }
    let request = EnghiRequest::Capture {
        text: text.to_owned(),
        // What was typed beside a buffer that may hold secrets may have been read off it.
        tidy: !ctx.answer_around_secret(),
    };
    ctx.editor.request_enghi(request);
    ctx.request_redraw();
    Ok(())
}

fn browse_gtd(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_enghi(EnghiRequest::BrowseGtd);
    ctx.request_redraw();
    Ok(())
}

/// Asks the host for the task list's `act`.
fn ask(ctx: &mut Ctx<'_>, act: TaskListAct) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_enghi(EnghiRequest::TaskList(act));
    ctx.request_redraw();
    Ok(())
}

fn open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Open)
}

fn down(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Down)
}

fn up(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Up)
}

fn next_list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::NextList)
}

fn previous_list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::PreviousList)
}

fn reload(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Reload)
}

fn someday(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Someday)
}

fn done(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Done)
}

fn skip(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::Skip)
}

fn open_url(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::OpenUrl)
}

fn open_page(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TaskListAct::OpenPage)
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Reach};
    use oso_core::editor::EnghiRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn the_commands_ask_the_host() {
        let mut editor = editor("text");
        for name in ["enghi-status", "enghi-browse-gtd"] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
        }
        assert_eq!(
            editor.take_enghi_requests(),
            [EnghiRequest::Status, EnghiRequest::BrowseGtd]
        );
    }

    /// Runs `enghi-capture` with `answer`, yanked from a secret if `secret`, typed around one
    /// shown if `around`; what it said if it failed, and what it asked.
    fn capture(
        answer: &str,
        secret: bool,
        around: bool,
    ) -> (Result<(), String>, Vec<EnghiRequest>) {
        use oso_core::command::{Ctx, ExecuteError, Invocation};
        let mut editor = editor("text");
        let registry = crate::commands::registry();
        let id = registry.lookup("enghi-capture").unwrap();
        let invocation = Invocation {
            answer: Some(answer),
            answer_secret: secret,
            answer_around_secret: around,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(&mut editor, invocation);
        let result = (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        });
        (result, editor.take_enghi_requests())
    }

    #[test]
    fn a_capture_asks_for_its_trimmed_line_tidied_unless_around_a_secret() {
        let tidied = EnghiRequest::Capture {
            text: "buy milk".into(),
            tidy: true,
        };
        assert_eq!(
            capture("  buy milk \n", false, false),
            (Ok(()), vec![tidied])
        );
        let untidied = EnghiRequest::Capture {
            text: "buy milk".into(),
            tidy: false,
        };
        assert_eq!(capture("buy milk", false, true), (Ok(()), vec![untidied]));
    }

    #[test]
    fn an_empty_long_or_secret_capture_is_refused_and_asks_nothing() {
        let (said, asked) = capture(" \t ", false, false);
        assert_eq!(said, Err("Nothing to capture".to_owned()));
        assert!(asked.is_empty());
        let (said, asked) = capture("token", true, false);
        assert_eq!(
            said,
            Err("A capture holding what may be secret is not sent".to_owned())
        );
        assert!(asked.is_empty());
        let long = "a".repeat(super::MAX_CAPTURE + 1);
        let (said, asked) = capture(&long, false, false);
        assert!(said.is_err(), "{said:?}");
        assert!(asked.is_empty());
        let most = "a".repeat(super::MAX_CAPTURE);
        assert_eq!(capture(&most, false, false).0, Ok(()));
    }

    #[test]
    fn the_task_list_s_commands_ask_the_host_for_their_act() {
        use oso_core::editor::TaskListAct;
        let mut editor = editor("text");
        let expected = [
            ("enghi-task-list", TaskListAct::Open),
            ("enghi-list-down", TaskListAct::Down),
            ("enghi-list-up", TaskListAct::Up),
            ("enghi-list-next", TaskListAct::NextList),
            ("enghi-list-previous", TaskListAct::PreviousList),
            ("enghi-list-reload", TaskListAct::Reload),
            ("enghi-list-someday", TaskListAct::Someday),
            ("enghi-list-done", TaskListAct::Done),
            ("enghi-list-skip", TaskListAct::Skip),
            ("enghi-list-open-url", TaskListAct::OpenUrl),
            ("enghi-list-open-page", TaskListAct::OpenPage),
        ];
        for (name, _) in expected {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
        }
        let asked: Vec<EnghiRequest> = expected
            .iter()
            .map(|(_, act)| EnghiRequest::TaskList(*act))
            .collect();
        assert_eq!(editor.take_enghi_requests(), asked);
    }

    #[test]
    fn every_command_is_hidden_and_needs_the_person() {
        let registry = crate::commands::registry();
        for name in super::HIDDEN {
            assert!(registry.lookup(name).is_some(), "{name}");
        }
        for command in super::COMMANDS {
            assert!(super::HIDDEN.contains(&command.name), "{}", command.name);
            assert_eq!(command.reach, Reach::Person, "{}", command.name);
        }
    }
}
