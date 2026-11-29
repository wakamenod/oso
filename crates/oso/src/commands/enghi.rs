//! enghi, the client of the person's local wiki and GTD server (ADR 0191). The commands only
//! ask: the host calls enghi through curl and opens its pages on a thread of its own. Until
//! `[enghi] url` is set, they are hidden: `M-x` leaves them out and nothing of enghi runs.
//!
//! Must not depend on: processes or `bindings`; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{EnghiRequest, TaskListAct};

/// The names the host hides while `[enghi] url` is not set. enghi has no menu.
pub const HIDDEN: [&str; 13] = [
    "enghi-browse-gtd",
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
