//! Commands for agent sessions (ADR 0121): starting a hosted `claude`, resuming and forking a
//! stopped one, and explaining a saved screen with the rules in force, for writing a rule; and
//! seeing what needs the person: `*Spaces*`, the switch float, the next session waiting or
//! done, spaces and zoom, and a session's live explanation. `list` holds `*Spaces*`'s own
//! keys, `mode` session mode's commands on a session's own buffer (ADR 0132), `native` a native
//! session's buffer's keys (ADR 0165), and `send` sending
//! to a session and mentioning one. `session.rs` beside it is the editing session's: cancelling and exiting.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host, whose start thread and sessions worker do the work.
//!
//! What starts or resumes a session needs a person at the keyboard: a session runs a process.
//! So does what puts a session's terminal or `*Spaces*` in front of the person's keys, as the
//! host selects the window after the command (the author's choice, 2026-11-13).
//! `session-switch` and `session-explain` are `Look`: the first completes over a list the agent
//! channel cannot answer, and the second shows only a buffer withheld from agents.

mod composer;
mod delete;
mod finish;
mod hosts;
mod list;
mod mode;
mod native;
mod pick;
mod plan;
mod pulls;
mod references;
mod report;
mod request;
mod search;
mod send;
mod sound;
mod spaces;
mod wake;

pub(super) use composer::hide as hide_composer;
pub use composer::{
    COMMANDS as COMPOSER_COMMANDS, EFFORT_LIST, MODEL_LIST, SLASH_LIST, composer_argument,
};
pub use delete::{COMMANDS as DELETE_COMMANDS, KEYS as DELETE_KEYS};
pub use finish::{COMMANDS as FINISH_COMMANDS, KEYS as FINISH_KEYS};
pub use hosts::{COMMANDS as HOST_COMMANDS, KEYS as HOST_KEYS};
pub use list::COMMANDS as LIST_COMMANDS;
/// What `?` says in `*Spaces*`, for the test that holds it to the pane's keymap.
#[cfg(test)]
pub use list::LEGEND;
pub use list::{FOLDS, NO_MARK, ROW_MARKS, SESSION_RENAME_TO, row_mark};
pub use mode::{ARCHIVE_LABEL, COMMANDS as MODE_COMMANDS, PIN_LABEL, SESSION_HELP, agents_menu};
pub use native::{COMMANDS as NATIVE_COMMANDS, REMOTE_CONFIRMED, VISIT_PICK};
pub use pick::{COMMANDS as PICK_COMMANDS, KEYS as PICK_KEYS, PICK};
pub use plan::{COMMANDS as PLAN_COMMANDS, PLAN_CONFIRMED, REQUEST_NOTE};
pub(crate) use pulls::prompt_label as pull_prompt_label;
pub use pulls::{COMMANDS as PULL_COMMANDS, KEYS as PULL_KEYS, PULL_REPOSITORIES};
#[cfg(test)]
pub(crate) use references::put_file;
pub use references::{
    NO_SOURCE, Reference, Referred, Standing, counted, open_list, referred, standing,
};
pub use report::{COMMANDS as REPORT_COMMANDS, KEYS as REPORT_KEYS};
pub use request::{COMMANDS as REQUEST_COMMANDS, OWN_TEXT};
pub use search::COMMANDS as SEARCH_COMMANDS;
pub use send::{
    COMMANDS as SEND_COMMANDS, MAX_SEND_BYTES, MENTION_LIST, SEND_LIST, YANK_IMAGE, too_large,
};
pub use sound::COMMANDS as SOUND_COMMANDS;
pub use spaces::{
    ANOTHER_DIRECTORY, ARCHIVED_LIST, CLOSE_LIST, COMMANDS as SPACE_COMMANDS, MEMBERS_LIST,
    MOVES_LIST, NEW_REPOSITORIES_LIST, REPOSITORIES_LIST, SESSION_MOVE_TO, SPACE_ISSUE_TO,
    SPACE_NEW_DIRECTORY, SPACE_NEW_REPOSITORY, SPACE_RENAME_TO, SPACES_OFF, WORKTREE_MOVE_TO,
    needs_spaces,
};
pub use wake::{COMMANDS as WAKE_COMMANDS, list_rules as list_wake_rules};
// The host's test checks the names against its rules (ADR 0302).
#[cfg(test)]
pub use wake::WAKE_RULES;

use std::path::PathBuf;

use oso_core::command::{ArgSpec, Args, Choice, Command, CommandError, Ctx, Reach};
use oso_core::editor::{PickAct, SessionRequest};

/// The commands that answer a native session's request: its plan's, its plan's edit's, its call's
/// line's, and the question's before one of them.
pub const ANSWERS: &[&str] = &[
    "native-plan-approve-accept-edits",
    "native-plan-approve-auto",
    "native-plan-approve",
    PLAN_CONFIRMED,
    "native-request-allow",
    "native-request-deny",
    "native-request-note",
    // A call's questions' float's: an option taken or toggled, or picked by its digit, every answer
    // sent, or the questions declined (ADR 0310).
    "native-request-take",
    "native-request-pick",
    "native-request-answer",
    "native-request-decline",
    // The yes that connects a session to claude.ai (ADR 0181).
    REMOTE_CONFIRMED,
];

/// The commands that take what was written for such an answer in its prompt.
pub const WRITTEN: &[&str] = &[REQUEST_NOTE, OWN_TEXT];

/// The list `session-switch` completes over: each session's buffer name.
pub const SESSIONS_LIST: &str = "sessions";

/// The list `space-session-switch` completes over: the buffer name of each session of the space
/// in front.
pub const SPACE_SESSIONS_LIST: &str = "space-sessions";

/// The list `space-switch` completes over: each space's name.
pub const SPACES_LIST: &str = "spaces";

/// The list `session-adopt` completes over: Claude Code's conversations that oso does not host.
pub const ADOPT_LIST: &str = "adoptable";

/// The history of `session-adopt`'s answers, which names its prompt.
const ADOPT_HISTORY: &str = "session-adopt";

/// Whether the prompt of a command over `list` keeps the order the host gave: `session-adopt`
/// lists live sessions, then the newest stopped ones, an order a history or the names' lengths
/// must not undo; a native session's models and effort levels come in the CLI's order, the
/// levels from the least (part 3c); `space-close` lists the space in front first, which `RET`
/// alone closes; the session switches list the space in front's sessions first, the one shown
/// last first, which `RET` alone shows.
pub fn listed_in_given_order(list: &str) -> bool {
    [
        ADOPT_LIST,
        MODEL_LIST,
        EFFORT_LIST,
        CLOSE_LIST,
        NEW_REPOSITORIES_LIST,
        SESSIONS_LIST,
        SPACE_SESSIONS_LIST,
        super::side_question::SIDE_SESSIONS_LIST,
    ]
    .contains(&list)
}

/// Whether the prompt of a command over `list` takes any text as its answer, not only a
/// candidate's: a repository's path need not be one oso knows yet, nor a model's full name one
/// the CLI lists (part 3c).
pub fn listed_takes_input(list: &str) -> bool {
    spaces::listed_takes_input(list) || list == MODEL_LIST
}

/// Whether `prompt` is `session-adopt`'s, whose answer the host looks up in the list it
/// showed.
pub fn is_adopt_prompt(prompt: &oso_core::minibuffer::Prompt) -> bool {
    matches!(
        prompt.kind(),
        oso_core::minibuffer::Kind::Complete { history } if history == ADOPT_HISTORY
    )
}

/// The programs a session may run on, which the host lists where there is a choice (ADR 0341).
pub const DRIVERS_LIST: &str = "session-drivers";

/// The sessions commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "claude",
        doc: "Start a session in a buffer: Claude Code in `*claude: NAME*`, or opencode in `*opencode: NAME*` where `[sessions] driver` says so.\n\nAt the root of a project you trust, it is a native session: its conversation shows as oso's own rows, with a composer under them, and Claude Code asks it no trust question. Elsewhere, or with `[sessions] mode = \"tui\"`, it is Claude Code's TUI in a terminal. It runs in the selected buffer's project root, else the directory the buffer stands in, as a new terminal does (from a terminal, the one it started in), else the directory oso started in. In `*Spaces*`, it runs where the row at point is: a project's main checkout, a worktree, or a session's worktree (`c`). It is named after that directory, then `-2`, `-3` for more there. Where sessions not archived run in that directory already, a float offers them first (`session-pick`): `+ New session`, selected, then those sessions, newest first, ten of them and a row for the older ones, which typing finds too; `RET` starts the new one or shows the session, `TAB` marks a session and `C-k` archives the marked ones, else the selected one. With `C-u`, a directory is read first, then a name, and no float opens; where opencode is set up, the program to run is read before them; one that a secret was yanked into is refused. oso gives the session its id, its name and an `oso` MCP server for this instance, and, in a terminal, no permission option: it starts in the mode your own Claude Code settings give it. It runs as your login shell would, or `[sessions] claude` names the executable. It turns the agent channel on, as the session's tools need it.",
        args: ArgSpec::DirectoryAndTextOnPrefix {
            choice: Some(Choice {
                list: DRIVERS_LIST,
                prompt: "Session on:",
                history: "session-driver",
            }),
            directory: "Session in directory:",
            directory_history: "session-directory",
            prompt: "Session name:",
            history: "session-name",
        },
        reach: Reach::Person,
        run: claude,
        state: None,
    },
    Command {
        name: "session-resume",
        doc: "Resume the stopped session whose buffer this is, in the same buffer.\n\nA session resumes as it ran: a TUI one in its terminal, and a native one natively, keeping its rows, with its composer selected, only at the root of a project trusted now; else it says why, and `session-fork` continues it in a terminal. It is refused while Claude Code's registry has a live process for the same conversation, which it names, and it then offers `session-fork`. opencode has no such registry: oso does not notice another process on the same conversation. Five seconds after it resumes, the registry is read again, and two live processes for one conversation give a warning.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_resume,
        state: None,
    },
    Command {
        name: "session-fork",
        doc: "Copy the conversation of the session whose buffer this is under a new id, and run the copy in a new buffer.\n\nThe copy runs beside the original, which goes on as it was. At the root of a project trusted now, the copy is a native session, which Claude Code asks no trust question of; elsewhere, or with `[sessions] mode = \"tui\"`, it runs in a terminal.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_fork,
        state: None,
    },
    Command {
        name: "session-switch-mode",
        doc: "Switch the session whose buffer this is to its other mode: a native session to Claude Code's TUI in a terminal, and a TUI session back to native.\n\nA native session switches while it is idle, done or stopped: not while its process starts, a turn is under way, it is being interrupted, its permission mode is being changed, it asks you something, or messages are queued. Its `claude -p` ends first; once it ended, the TUI resumes its conversation in a terminal, `*claude: NAME*`, in the permission mode, with the model and effort it held. The TUI may ask Claude Code's own trust question. The transcript is set aside as `*native: NAME*`, read-only, and sends nothing. A TUI session switches back while its screen says it is idle, done or ready for review, or while it is stopped, only at the root of a project trusted now, as a native resume: its `claude` is hung up, and once it is gone the session resumes natively in its transcript set aside, or a new one. A TUI this command started that you end yourself, as `/exit` does, comes back natively at once. Only one process ever writes the conversation: each start waits for the other mode's process to end, and is refused while Claude Code's registry has a live process for it, as `session-resume` is.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_switch_mode,
        state: None,
    },
    Command {
        name: "session-adopt",
        doc: "Bring a Claude Code session started outside oso under oso: resume it in a new buffer, `*claude: NAME*`, read with completion.\n\nAt the root of a project trusted now, it resumes as a native session, as a new one starts; elsewhere, or with `[sessions] mode = \"tui\"`, in a terminal.

The list holds the sessions oso does not host: those Claude Code's registry says run, then those that stopped in the last 30 days, newest first, each with its directory and age. A session that runs elsewhere must be stopped there first: oso cannot move a live process, and resuming it twice would fork its conversation silently, so it refuses and offers `session-fork`. If the session was working when it stopped, its last turn may be cut short: ask it to go on. Of a transcript, oso reads only the session's id, its name, when it changed and its directory.",
        args: ArgSpec::Listed {
            list: ADOPT_LIST,
            prompt: "Adopt session:",
            history: ADOPT_HISTORY,
        },
        reach: Reach::Person,
        run: session_adopt,
        state: None,
    },
    Command {
        name: "session-explain-file",
        doc: "Explain a saved screen of a hosted session, its path read with completion, with the rules in force.\n\n`*Session explain*` shows the state the rules give, the rule that matched and whether it is bundled or local, the region's text, or why no rule matched. It reads at most 256 KiB, the last 40 non-empty lines, for writing a rule in `agent-rules/claude.toml` beside `config.toml`. Only the person runs it: the screen may hold what an agent must not read.",
        args: ArgSpec::File {
            prompt: "Explain screen file:",
            history: "file",
        },
        reach: Reach::Person,
        run: session_explain_file,
        state: None,
    },
    Command {
        name: "sessions",
        doc: "Show `*Spaces*` in the side window at the frame's left, or hide it; the selected window stays selected. `sessions-select` moves into it.

It lists the spaces, their repositories, worktrees and sessions, or the sessions by state (`s`). `C-x o` passes the side window over, and `C-x 1` keeps it. Once hidden, it does not show by itself again until oso restarts.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: sessions,
        state: None,
    },
    Command {
        name: "sessions-select",
        doc: "Select `*Spaces*`, showing it first if it is hidden; while it is selected, go back to the tree's window selected last.

`C-c a o` runs it in every buffer, terminals among them, and `q` in the pane. `sessions` shows or hides the pane without selecting it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: sessions_select,
        state: None,
    },
    Command {
        name: "session-switch",
        doc: "Show a session, read with completion over the sessions, switching to its space.

Each session reads as `*Spaces*` calls it, after its state's mark, with its state, space, name and recap after it: `&needs` keeps those that need input. In a space of two or more repositories, the space is followed by the session's repository. The space in front's come first, the one shown last first.",
        args: ArgSpec::Listed {
            list: SESSIONS_LIST,
            prompt: "Session:",
            history: "session",
        },
        reach: Reach::Look,
        run: session_switch,
        state: None,
    },
    Command {
        name: "space-session-switch",
        doc: "Show a session of the space in front, read with completion over its sessions.

Each session reads as `*Spaces*` calls it, after its state's mark, with its state, name and recap after it, the one shown last first. In a space of two or more repositories, each names its repository in a dim column after its name, and what is typed matches the repository as it matches the name: `site` keeps the sessions of `weather-site`. `session-switch` reads every space's.",
        args: ArgSpec::Listed {
            list: SPACE_SESSIONS_LIST,
            prompt: "Session in space:",
            history: "session",
        },
        reach: Reach::Look,
        run: session_switch,
        state: None,
    },
    Command {
        name: "session-next-waiting",
        doc: "Show the next session that needs input, switching to its space: of those you have not gone to, the longest waiting, then those you left unanswered.\n\n`request-go` goes to agents' questions too.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_next_waiting,
        state: None,
    },
    Command {
        name: "session-next-done",
        doc: "Show the session done or ready for review longest, switching to its space.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: session_next_done,
        state: None,
    },
    Command {
        name: "sessions-tidy",
        doc: "List the sessions to archive, with their buffers, and ask once: the stopped and failed sessions of closed spaces, and the stopped sessions untouched for 7 days, or as many as a numeric prefix argument says.

Pinned and running sessions are never listed. `y` archives every one listed that still may be; the conversations stay, and `A` under `Archived` brings one back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: sessions_tidy,
        state: None,
    },
    Command {
        name: "space-switch",
        doc: "Switch to a space, read with completion: the workplace of an issue, with its repositories, sessions and its own windows.

The windows of the space left are kept for when it is shown again. A space shown the first time shows the session of its own shown last and the file of its places shown last side by side, the session's selected, or `*scratch*` alone with neither.

Then it shows the space's orchestrator, else the first session its rows in `*Spaces*` list that has a buffer, in the window that shows it, else in the selected window; the space in front's too.",
        args: ArgSpec::Listed {
            list: SPACES_LIST,
            prompt: "Space:",
            history: "space",
        },
        reach: Reach::Person,
        run: space_switch,
        state: None,
    },
    Command {
        name: "space-zoom",
        doc: "Show the selected window alone, and the space's windows again.

Back, the window it was zoomed from shows what the zoomed window showed, where it was.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_zoom,
        state: None,
    },
    Command {
        name: "session-explain",
        doc: "Explain the last look at the screen of the session whose terminal is this buffer.

`*Session explain*` shows the state the rules gave, the rule that matched, the region's text, the debounce and the registry's status. The agent channel cannot read it.",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: session_explain,
        state: None,
    },
];

fn sessions(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    // Hidden, the host sees it gone, and keeps it hidden (ADR 0140, as amended).
    ctx.editor.request_session(SessionRequest::TogglePane);
    Ok(())
}

fn sessions_select(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::ShowList);
    Ok(())
}

/// The answer a `Listed` prompt read, or an error saying there is none.
fn answer(ctx: &Ctx<'_>, none: &str) -> Result<String, CommandError> {
    super::not_in_prompt(ctx)?;
    match ctx.answer() {
        Some(answer) if !answer.is_empty() => Ok(answer.to_owned()),
        _ => Err(CommandError::new(none.to_owned())),
    }
}

fn session_switch(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx, "No session")?;
    ctx.editor.request_session(SessionRequest::Switch(name));
    Ok(())
}

fn session_next_waiting(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::NextWaiting);
    Ok(())
}

fn sessions_tidy(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let days = (args.prefix())
        .map(u32::try_from)
        .transpose()
        .map_err(|_| CommandError::new("sessions-tidy takes a number of days, 0 or more"))?;
    ctx.editor.request_session(SessionRequest::Tidy { days });
    Ok(())
}

fn session_next_done(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::NextDone);
    Ok(())
}

fn space_switch(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx, "No space")?;
    ctx.editor.request_session(SessionRequest::Space(name));
    Ok(())
}

fn space_zoom(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::Zoom);
    Ok(())
}

fn session_explain(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = mode::here(ctx.editor).0;
    ctx.editor.request_session(SessionRequest::Explain(buffer));
    Ok(())
}

fn claude(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    super::refuse_secret_answer(
        ctx,
        "A directory or name holding what may be secret is not used",
    )?;
    let read = ctx.directory_and_text();
    // With no prefix argument, the sessions already where it would start are offered first
    // (ADR 0333).
    if read.is_none() {
        ctx.editor
            .request_session(SessionRequest::Pick(PickAct::Offer));
        return Ok(());
    }
    let given = |text: &str| (!text.trim().is_empty()).then(|| text.to_owned());
    let directory = read
        .and_then(|(directory, _)| given(directory))
        .map(PathBuf::from);
    let name = read.and_then(|(_, name)| given(name));
    let driver = ctx.choice().map(str::to_owned);
    ctx.editor.request_session(SessionRequest::Start {
        driver,
        name,
        directory,
    });
    Ok(())
}

fn session_resume(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = mode::here(ctx.editor).0;
    ctx.editor.request_session(SessionRequest::Resume(buffer));
    Ok(())
}

fn session_adopt(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let pick = answer(ctx, "No session to adopt")?;
    ctx.editor.request_session(SessionRequest::Adopt(pick));
    Ok(())
}

fn session_fork(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = mode::here(ctx.editor).0;
    ctx.editor.request_session(SessionRequest::Fork(buffer));
    Ok(())
}

fn session_switch_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = mode::here(ctx.editor).0;
    ctx.editor
        .request_session(SessionRequest::SwitchMode(buffer));
    Ok(())
}

fn session_explain_file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let path = ctx.answer().unwrap_or_default();
    if path.is_empty() {
        return Err(CommandError::new("No file to explain"));
    }
    ctx.editor
        .request_session(SessionRequest::ExplainFile(PathBuf::from(path)));
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{Editor, PickAct, SessionRequest};

    use super::super::tests::editor;

    fn explain(editor: &mut Editor, answer: &str) -> Result<(), String> {
        let registry = crate::commands::registry();
        let id = registry.lookup("session-explain-file").unwrap();
        let invocation = Invocation {
            answer: Some(answer),
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        registry
            .execute(id, &mut ctx, Args::NONE)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn sessions_tidy_asks_for_as_many_days_as_its_prefix_says() {
        let mut editor = editor("");
        let registry = crate::commands::registry();
        let id = registry.lookup("sessions-tidy").unwrap();
        let mut tidy = |args| {
            let mut ctx = Ctx::invoked(&mut editor, Invocation::default());
            let ran = registry
                .execute(id, &mut ctx, args)
                .map_err(|e| e.to_string());
            (ran, editor.take_session_requests())
        };
        assert_eq!(
            tidy(Args::NONE),
            (Ok(()), vec![SessionRequest::Tidy { days: None }])
        );
        assert_eq!(
            tidy(Args::numeric(2)),
            (Ok(()), vec![SessionRequest::Tidy { days: Some(2) }])
        );
        let (refused, asked) = tidy(Args::numeric(-1));
        assert!(refused.is_err_and(|why| why.contains("0 or more")));
        assert!(asked.is_empty());
    }

    #[test]
    fn the_path_read_goes_to_the_host() {
        let mut editor = editor("");
        assert_eq!(explain(&mut editor, "/tmp/screen.txt"), Ok(()));
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::ExplainFile(PathBuf::from(
                "/tmp/screen.txt"
            ))]
        );
    }

    fn run(editor: &mut Editor, name: &str, answer: Option<&str>, second: Option<&str>) {
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        let invocation = Invocation {
            answer,
            second,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        registry.execute(id, &mut ctx, Args::NONE).unwrap();
    }

    #[test]
    fn claude_asks_for_a_session_with_what_the_prompts_read_and_else_offers_those_there() {
        let mut editor = editor("");
        run(&mut editor, "claude", None, None);
        run(&mut editor, "claude", Some("/p/oso"), Some("api fix"));
        // `C-u` with both left empty starts one, as before: no float (ADR 0333).
        run(&mut editor, "claude", Some(""), Some(" "));
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::Pick(PickAct::Offer),
                SessionRequest::Start {
                    driver: None,
                    name: Some("api fix".into()),
                    directory: Some(PathBuf::from("/p/oso"))
                },
                SessionRequest::Start {
                    driver: None,
                    name: None,
                    directory: None
                },
            ]
        );
    }

    #[test]
    fn resume_fork_and_switch_name_the_selected_buffer() {
        let mut editor = editor("");
        let buffer = editor.window().buffer();
        run(&mut editor, "session-resume", None, None);
        run(&mut editor, "session-fork", None, None);
        run(&mut editor, "session-switch-mode", None, None);
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::Resume(buffer),
                SessionRequest::Fork(buffer),
                SessionRequest::SwitchMode(buffer)
            ]
        );
    }

    #[test]
    fn the_switches_need_an_answer_and_name_it() {
        let registry = crate::commands::registry();
        let mut editor = editor("");
        for (name, none) in [
            ("session-switch", "No session"),
            ("space-session-switch", "No session"),
            ("space-switch", "No space"),
        ] {
            let id = registry.lookup(name).unwrap();
            let invocation = Invocation {
                answer: Some(""),
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let error = registry.execute(id, &mut ctx, Args::NONE).unwrap_err();
            assert!(error.to_string().contains(none), "{error}");
        }
        assert!(editor.take_session_requests().is_empty());
        run(&mut editor, "session-switch", Some("*claude: api*"), None);
        run(
            &mut editor,
            "space-session-switch",
            Some("*claude: fix*"),
            None,
        );
        run(&mut editor, "space-switch", Some("oso/fix-1"), None);
        run(&mut editor, "sessions", None, None);
        run(&mut editor, "sessions-select", None, None);
        assert_eq!(
            editor.take_session_requests(),
            [
                SessionRequest::Switch("*claude: api*".into()),
                SessionRequest::Switch("*claude: fix*".into()),
                SessionRequest::Space("oso/fix-1".into()),
                SessionRequest::TogglePane,
                SessionRequest::ShowList,
            ]
        );
    }

    #[test]
    fn no_path_asks_nothing() {
        let mut editor = editor("");
        assert!(explain(&mut editor, "").unwrap_err().contains("No file"));
        assert!(editor.take_session_requests().is_empty());
    }
}
