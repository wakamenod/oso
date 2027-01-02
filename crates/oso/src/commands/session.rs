//! Commands for the session as a whole: cancelling what is in progress, and
//! exiting, at once or once the terminals are idle (ADR 0034, ADR 0059, ADR 0071, ADR 0133).
//! Each cancels a restart that waits for the native sessions (ADR 0165, part 4b).
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the
//! host-owned state and does not know its keys.

use oso_core::buffer::{BufferId, Mode, PageKeys};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BrowserRequest, Editor, GitRequest, Quit};
use oso_core::minibuffer::Third;

/// The session commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "keyboard-quit",
        doc: "Cancel what is in progress, one thing at a time.\n\nA pending prefix key or prefix argument goes first, in the key resolver. Then the region is hidden, then the innermost prompt or question closes, and runs nothing, and then isearch takes away a failing part, or else ends where it began. On a web page whose keys go to a field, it leaves the field. In a git status or its log, it also stops what git runs there. With nothing else to do, it cancels an exit or an `oso-restart` that waits, and at last hides a native session's composer, its text kept.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: keyboard_quit,
        state: None,
    },
    Command {
        name: "save-buffers-kill-terminal",
        doc: "Exit oso, if nothing is at risk.\n\nWith a modified buffer, a save running, a session's turn under way, or a program running in a terminal, this asks whether to exit, and says how many. It names the sessions with a turn under way, the terminals with a job running, and the repositories git commits in. `y` exits, unless more is at risk by then, when it asks again, and a save still running then gets to finish. With work under way, `w` waits for it, as `quit-when-idle` does. An `oso-restart` that waits is cancelled.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: save_buffers_kill_terminal,
        state: None,
    },
    Command {
        name: "quit-when-idle",
        doc: "Exit oso once no session has a turn under way, no terminal runs a job, and git commits nowhere.\n\nYou go on working meanwhile. Once every terminal and session has been idle for 2 seconds, oso exits as `C-x C-c` would, and if more is at risk by then than you agreed to lose, or a review comment of yours is not sent, it stops and says so instead. `C-x C-c` cancels, as it asks again and only `w` waits again, and so does `C-g` where oso has the keys: a terminal sends it to its program. A shell started with no job control, as `sh -c` is, shows no job, and a job in the background is not waited for. An `oso-restart` that waits is cancelled.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: quit_when_idle,
        state: None,
    },
];

/// The most buffers a list in an exit's question names; the rest are counted.
const NAMED: usize = 3;
/// The most characters of a command a question names.
const MAX_NAMED_COMMAND: usize = 60;

/// `C-g` with nothing else to quit: drops a run asked for before its file's project was known (ADR 0361), or stops the
/// sorting or filtering of the list of a table's rows it is in (ADR 0384), else a `session-resume` that waits for a
/// host (ADR 0341), else an `M-!` that runs (ADR 0261). Whether it did any.
fn stops_a_command(ctx: &mut Ctx<'_>) -> bool {
    let output = (ctx.editor).shell_output_named(super::shell_command::OUTPUT_NAME);
    if ctx.editor.drop_early() || ctx.editor.stop_listing() {
        ctx.editor.echo("Quit");
    } else if ctx.editor.resume_asks() {
        ctx.editor.set_resume_asks(false);
        ctx.editor.echo("Quit");
    } else if output.is_some_and(|output| ctx.editor.shell_runs().any(|id| id == output)) {
        ctx.editor
            .request_shell_command(oso_core::editor::ShellCommandRequest::Stop);
    } else {
        return false;
    }
    ctx.request_redraw();
    true
}

fn keyboard_quit(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    // Whatever else it does, a person's `C-g` drops a search for cursors (ADR 0091).
    ctx.editor.drop_cursor_search();
    // A review comment's draft that holds text goes to the kill ring, which is said in place
    // of "Quit" (ADR 0122).
    let draft_kept = ctx.editor.draft().is_some() && !ctx.editor.current().1.text().is_empty();
    let waited = ctx.editor.waiting_prompts().len();
    let saved_some = ctx.editor.saves_some();
    let quit = ctx.editor.quit();
    if quit != Quit::Nothing {
        ctx.request_redraw();
    }
    // The agent's question was put off, not answered: it waits on (ADR 0315).
    if quit == Quit::Prompt && ctx.editor.waiting_prompts().len() > waited {
        ctx.editor
            .echo("The agent's question waits: C-c C-j goes back to it");
        return Ok(());
    }
    // `C-x s` said what it saved, in place of "Quit".
    if quit == Quit::Prompt && saved_some && !ctx.editor.saves_some() {
        return Ok(());
    }
    if quit == Quit::Prompt && draft_kept {
        ctx.editor.echo("Draft in the kill ring: C-y");
        return Ok(());
    }
    // The search goes on, and its line stays (ADR 0082).
    if quit == Quit::SearchStep {
        return Ok(());
    }
    // A file operation stops after the file in hand, and says how far it got (ADR 0134).
    if quit == Quit::Operation {
        ctx.editor.echo("Stopping after the file in hand…");
        return Ok(());
    }
    // In a git status or its log it stops what git runs in the repository, if anything, which
    // the host says (ADR 0127, step 1b).
    if quit == Quit::Nothing {
        let (window, buffer) = ctx.editor.current();
        // On a web page whose keys go to a field, it leaves the field, so that the page's keys
        // are oso's again (ADR 0313).
        let in_field = (buffer.page_line()).is_some_and(|line| line.keys == PageKeys::Field);
        if in_field {
            let buffer = window.buffer();
            ctx.editor
                .request_browser(BrowserRequest::LeaveField(buffer));
            return Ok(());
        }
        if matches!(buffer.mode(), Mode::GitStatus | Mode::GitLog) {
            let buffer = window.buffer();
            ctx.editor.request_git(GitRequest::Stop { buffer });
        }
        // Else it stops an `M-!` that runs, which the host says (ADR 0261).
        if stops_a_command(ctx) {
            return Ok(());
        }
    }
    // With nothing else to do, it cancels an exit that waits for the terminals (ADR 0133).
    if quit == Quit::Nothing && ctx.editor.quit_when_idle() {
        ctx.editor.set_quit_when_idle(false);
        // What the person agreed to lose for that exit is asked about again next time.
        ctx.editor.reset_exit_guard();
        ctx.editor.echo("Quit when idle cancelled");
        ctx.request_redraw();
        return Ok(());
    }
    // And a restart that waits for the native sessions (ADR 0165, part 4b).
    if quit == Quit::Nothing && ctx.editor.restart_when_idle() {
        ctx.editor.set_restart_when_idle(false);
        ctx.editor.echo("Restart when idle cancelled");
        ctx.request_redraw();
        return Ok(());
    }
    // Then it drops a keyboard macro being recorded (ADR 0113).
    if quit == Quit::Nothing && ctx.editor.macro_recording() {
        ctx.editor
            .macro_cancel("Keyboard macro recording cancelled");
        ctx.request_redraw();
        return Ok(());
    }
    // Then the wait for a device's boot, which goes on (ADR 0357).
    if quit == Quit::Nothing && ctx.editor.device_waits() {
        (ctx.editor).request_device(oso_core::editor::DeviceRequest::StopWaiting);
        ctx.request_redraw();
        return Ok(());
    }
    // Last of all, in a native session's composer, it hides that (ADR 0308, as amended), but not a
    // `C-g` that ends an argument begun.
    if quit == Quit::Nothing && args.raw().is_none() && composes(ctx) {
        return super::agent_sessions::hide_composer(ctx);
    }
    log::debug!("Quit");
    ctx.editor.echo_done("Quit");
    Ok(())
}

/// Whether the keys go to a native session's composer.
fn composes(ctx: &Ctx<'_>) -> bool {
    ctx.editor.current().1.mode() == Mode::Composer
}

/// What quitting says of the shell commands that run in `shells`, which end with oso as
/// Emacs's processes do (ADR 0261).
fn shells_running(editor: &Editor, shells: &[BufferId]) -> Option<String> {
    match shells.len() {
        0 => None,
        1 => Some(format!(
            "1 shell command running in {}",
            running(editor, shells)
        )),
        n => Some(format!(
            "{n} shell commands running in {}",
            running(editor, shells)
        )),
    }
}

/// What quitting says of the Flutter apps whose logs are `apps`, which end with oso (ADR 0343).
fn apps_running(editor: &Editor, apps: &[BufferId]) -> Option<String> {
    match apps.len() {
        0 => None,
        1 => Some(format!("1 Flutter app runs in {}", names(editor, apps))),
        n => Some(format!("{n} Flutter apps run in {}", names(editor, apps))),
    }
}

/// What quitting says of the programs under the debugger whose outputs are `debugged`, which end with oso
/// (ADR 0371).
fn debugged(editor: &Editor, debugged: &[BufferId]) -> Option<String> {
    match debugged.len() {
        0 => None,
        1 => Some(format!(
            "1 program is debugged in {}",
            names(editor, debugged)
        )),
        n => Some(format!(
            "{n} programs are debugged in {}",
            names(editor, debugged)
        )),
    }
}

fn save_buffers_kill_terminal(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // An exit that waited for the terminals asks again, and waits again only on `w`; a
    // restart that waited for the native sessions is cancelled (ADR 0165, part 4b).
    ctx.editor.set_quit_when_idle(false);
    ctx.editor.set_restart_when_idle(false);
    let (turns, jobs) = busy(ctx.editor);
    let runs: Vec<BufferId> = ctx.editor.git_runs().collect();
    let shells: Vec<BufferId> = ctx.editor.shell_runs().collect();
    let apps: Vec<BufferId> = ctx.editor.flutter_runs().collect();
    // `w` does not wait for these: a program at a breakpoint never ends by itself.
    let programs: Vec<BufferId> = ctx.editor.debug_sessions().collect();
    // Comments of the person's not sent yet are lost with the editor when their review could
    // not be saved, and a draft always (ADR 0122, step 6), and work and programs in terminals
    // end with it (ADR 0120,
    // ADR 0133), as git's runs do (ADR 0127): one question says all of it.
    let mut lost = Vec::new();
    match super::review::unsent_everywhere(ctx.editor) {
        0 => {}
        1 => lost.push("1 comment of yours will be lost".to_owned()),
        n => lost.push(format!("{n} comments of yours will be lost")),
    }
    match turns.len() {
        0 => {}
        1 => lost.push(format!(
            "a turn is under way in {}",
            names(ctx.editor, &turns)
        )),
        _ => lost.push(format!(
            "turns are under way in {}",
            names(ctx.editor, &turns)
        )),
    }
    match jobs.len() {
        0 => {}
        1 => lost.push(format!("a job runs in {}", names(ctx.editor, &jobs))),
        _ => lost.push(format!("jobs run in {}", names(ctx.editor, &jobs))),
    }
    if !runs.is_empty() {
        lost.push(format!("git runs in {}", names(ctx.editor, &runs)));
    }
    lost.extend(shells_running(ctx.editor, &shells));
    lost.extend(apps_running(ctx.editor, &apps));
    lost.extend(debugged(ctx.editor, &programs));
    lost.extend(super::waited::lost_at_exit(ctx.editor));
    let work = [&turns, &jobs, &runs, &shells, &apps]
        .into_iter()
        .any(|ends| !ends.is_empty());
    let more = if work { " more" } else { "" };
    // Native turns are named but are no running terminal: the busy terminals, not the turns,
    // are the running terminals named already.
    let others = ctx.editor.running_terminals().count();
    match others.saturating_sub(ctx.editor.busy_terminals().count()) {
        0 => {}
        1 if work => lost.push("1 more terminal ends".to_owned()),
        1 => lost.push("1 terminal runs a program".to_owned()),
        n => lost.push(format!("{n}{more} terminals end")),
    }
    let lost = (!lost.is_empty()).then(|| lost.join(", and "));
    let question = match (ctx.editor.confirm_exit(ctx.confirmed()), lost) {
        (Ok(()), None) => return leave(ctx),
        (Ok(()), Some(_)) if ctx.confirmed() => return leave(ctx),
        (Ok(()), Some(lost)) => format!("{lost}; exit anyway?"),
        (Err(refused), None) => format!("{refused}; exit without saving?"),
        (Err(refused), Some(lost)) => format!("{lost}, and {refused}; exit without saving?"),
    };
    if !work {
        return ask(
            ctx,
            question,
            "save-buffers-kill-terminal",
            ["exit", "stay"],
        );
    }
    let third = Third {
        command: "quit-when-idle",
        verb: "wait",
    };
    ctx.editor
        .ask_with_third(
            question,
            "save-buffers-kill-terminal",
            ["exit", "stay"],
            third,
        )
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

/// The `y` and the `n` of the question about devices oso turned on, at an exit (ADR 0357).
pub(super) const EXIT_SHUT_DOWN: &str = "device-exit-shut-down";
pub(super) const EXIT_LEAVE_ON: &str = "device-exit-leave-on";

/// Exits, once the person said whether the devices oso turned on are to be shut down (ADR 0357):
/// one question for all of them, after what the exit itself asked.
fn leave(ctx: &mut Ctx<'_>) -> Result<(), CommandError> {
    let on = ctx.editor.devices_turned_on();
    let question = match on {
        [] => {
            ctx.request_exit();
            return Ok(());
        }
        [name] => format!("Shut down {name}?"),
        [first, second] => format!("Shut down {first} and {second}?"),
        many => format!("Shut down {} devices?", many.len()),
    };
    ctx.editor
        .ask_with_no(question, EXIT_SHUT_DOWN, EXIT_LEAVE_ON)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

/// The answer to [`leave`]'s question: exits, shutting those devices down if `shut_down`. Not an
/// answer to it, or with text at risk since, it asks as `C-x C-c` does.
#[cfg(target_os = "macos")]
pub(super) fn leave_devices(ctx: &mut Ctx<'_>, shut_down: bool) -> Result<(), CommandError> {
    if !ctx.confirmed() || ctx.editor.confirm_exit(true).is_err() {
        return save_buffers_kill_terminal(ctx, Args::NONE);
    }
    if shut_down {
        (ctx.editor).request_device(oso_core::editor::DeviceRequest::ShutDownAtExit);
    }
    ctx.request_exit();
    Ok(())
}

fn quit_when_idle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // From `M-x`, nothing was agreed to: the exit asks about unsaved text once idle. As `w` to
    // `C-x C-c`'s question, what that question named was.
    if !ctx.confirmed() {
        ctx.editor.reset_exit_guard();
    }
    ctx.editor.set_quit_when_idle(true);
    // The exit replaces a restart that waited (ADR 0165, part 4b).
    ctx.editor.set_restart_when_idle(false);
    let (turns, jobs) = busy(ctx.editor);
    let count = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    };
    let runs = ctx.editor.git_runs().count();
    let under_way: Vec<String> = [
        count(turns.len(), "turn", "turns"),
        count(jobs.len(), "job", "jobs"),
        count(runs, "git run", "git runs"),
    ]
    .into_iter()
    .flatten()
    .collect();
    ctx.editor.echo(if under_way.is_empty() {
        "Quitting when idle; C-x C-c n cancels".to_owned()
    } else {
        format!(
            "Quitting when idle: {} under way; C-x C-c n cancels",
            under_way.join(" and ")
        )
    });
    ctx.request_redraw();
    Ok(())
}

/// What is busy: the sessions with a turn under way or a question asked, hosted in a terminal
/// or native (ADR 0165), whose process the exit ends; then the terminals with a job running.
fn busy(editor: &Editor) -> (Vec<BufferId>, Vec<BufferId>) {
    let (mut turns, jobs): (Vec<BufferId>, Vec<BufferId>) =
        editor.busy_terminals().partition(|id| {
            editor
                .buffer(*id)
                .is_some_and(oso_core::buffer::Buffer::hosts_session)
        });
    turns.extend(editor.busy_native_sessions());
    (turns, jobs)
}

/// The names of the buffers `ids`, up to [`NAMED`], and how many more.
pub(crate) fn names(editor: &Editor, ids: &[BufferId]) -> String {
    let named: Vec<&str> = (ids.iter().take(NAMED))
        .filter_map(|id| editor.buffer(*id))
        .map(oso_core::buffer::Buffer::name)
        .collect();
    match ids.len().saturating_sub(NAMED) {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

/// The output buffers `ids`, as [`names`] has them, each with the command that runs there where it
/// was kept (ADR 0374): for a question to the person alone, never for what an agent is told.
pub(crate) fn running(editor: &Editor, ids: &[BufferId]) -> String {
    let named: Vec<String> = (ids.iter().take(NAMED))
        .filter_map(|id| {
            let name = editor.buffer(*id)?.name();
            Some(match editor.shell_run_command(*id) {
                Some(command) => format!("{name} ({})", brief(command)),
                None => name.to_owned(),
            })
        })
        .collect();
    match ids.len().saturating_sub(NAMED) {
        0 => named.join(", "),
        more => format!("{} and {more} more", named.join(", ")),
    }
}

/// `command` on one line, cut to [`MAX_NAMED_COMMAND`] characters.
pub(crate) fn brief(command: &str) -> String {
    let mut chars = (command.chars()).map(|c| if c.is_control() { ' ' } else { c });
    let mut said: String = chars.by_ref().take(MAX_NAMED_COMMAND).collect();
    if chars.next().is_some() {
        said.push('…');
    }
    said
}

/// Asks `question`, whose `y` runs `command`, and shows it, with `verbs` saying what `y`
/// and `n` do (ADR 0075).
pub(super) fn ask(
    ctx: &mut Ctx<'_>,
    question: String,
    command: &'static str,
    verbs: [&'static str; 2],
) -> Result<(), CommandError> {
    ctx.editor
        .ask_with(question, command, verbs)
        .map_err(|error| CommandError::new(error.to_string()))?;
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::buffer::Replacement;
    use oso_core::command::{Args, Effects};
    use oso_core::minibuffer::Kind;

    #[test]
    fn keyboard_quit_drops_a_resume_that_waits_for_a_host_and_says_so() {
        let mut editor = editor("");
        editor.set_resume_asks(true);
        let _ = run(&mut editor, "keyboard-quit", Args::NONE);
        assert!(!editor.resume_asks());
        assert_eq!(echo(&editor), "Quit");
    }

    #[test]
    fn keyboard_quit_leaves_a_page_s_field_with_nothing_else_to_cancel() {
        use oso_core::buffer::{PageKeys, PageLine};
        use oso_core::editor::BrowserRequest;
        let mut editor = editor("");
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let line = |keys| PageLine {
            keys,
            ..PageLine::default()
        };
        editor.set_page_line(page, line(PageKeys::Page));
        let _ = run(&mut editor, "keyboard-quit", Args::NONE);
        assert!(editor.take_browser_requests().is_empty());
        editor.set_page_line(page, line(PageKeys::Field));
        let _ = run(&mut editor, "keyboard-quit", Args::NONE);
        assert_eq!(
            editor.take_browser_requests(),
            vec![BrowserRequest::LeaveField(page)]
        );
    }

    #[test]
    fn keyboard_quit_changes_nothing() {
        let mut editor = editor("");
        assert_eq!(
            run(&mut editor, "keyboard-quit", Args::NONE),
            (Ok(()), Effects::default())
        );
    }

    #[test]
    fn save_buffers_kill_terminal_exits() {
        let mut editor = editor("");
        let (_, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert!(effects.exit);
        assert!(!effects.redraw);
    }

    #[test]
    fn save_buffers_kill_terminal_asks_once_while_a_terminal_runs_a_program() {
        let mut editor = editor("");
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.set_running(terminal, true);
        let (result, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.exit);
        let prompt = editor.prompt().expect("a question");
        assert_eq!(
            prompt.label(),
            "1 terminal runs a program; exit anyway? (y or n)"
        );
        editor.quit();
        let id = editor.window().buffer();
        let edit = Replacement {
            range: 0..0,
            text: "x",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        let (_, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert!(!effects.exit);
        assert_eq!(
            editor.prompt().expect("a question").label(),
            "1 terminal runs a program, and 1 modified buffer; exit without saving? (y or n)"
        );
    }

    #[test]
    fn save_buffers_kill_terminal_asks_with_a_modified_buffer() {
        let mut editor = editor("");
        let id = editor.window().buffer();
        let edit = Replacement {
            range: 0..0,
            text: "x",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        let (result, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.exit);
        let prompt = editor.prompt().expect("a question");
        assert_eq!(
            prompt.label(),
            "1 modified buffer; exit without saving? (y or n)"
        );
        assert_eq!(
            prompt.kind(),
            Kind::Question {
                yes: "save-buffers-kill-terminal",
                verbs: ["exit", "stay"],
                third: None,
                no: None,
            }
        );
    }

    fn echo(editor: &oso_core::editor::Editor) -> String {
        let mut status = oso_core::editor::Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        status.echo
    }

    fn run_confirmed(
        editor: &mut oso_core::editor::Editor,
        name: &str,
    ) -> (Result<(), String>, Effects) {
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        let invocation = oso_core::command::Invocation {
            confirmed: true,
            ..oso_core::command::Invocation::default()
        };
        let mut ctx = oso_core::command::Ctx::invoked(editor, invocation);
        let result = (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| e.to_string());
        (result, ctx.effects())
    }

    /// An editor with a hosted session whose turn is under way and a shell running a job,
    /// besides an idle shell.
    fn busy_editor() -> (oso_core::editor::Editor, [oso_core::buffer::BufferId; 3]) {
        let mut editor = editor("");
        let session = editor.add_terminal_buffer("*claude: docs*");
        editor.set_hosts_session(session, true);
        let job = editor.add_terminal_buffer("*terminal*");
        let idle = editor.add_terminal_buffer("*terminal*");
        for id in [session, job, idle] {
            editor.set_running(id, true);
        }
        editor.set_session_turn(session, true);
        editor.set_terminal_job(job, true);
        (editor, [session, job, idle])
    }

    #[test]
    fn an_exit_names_the_work_under_way_and_offers_to_wait_for_it() {
        let (mut editor, [_, job, _]) = busy_editor();
        let (result, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.exit);
        let prompt = editor.prompt().expect("a question");
        assert_eq!(
            prompt.label(),
            "a turn is under way in *claude: docs*, and a job runs in *terminal*, and 1 more \
             terminal ends; exit anyway? (y, n or w)"
        );
        let Kind::Question { third, .. } = prompt.kind() else {
            panic!("not a question");
        };
        assert_eq!(third.map(|third| third.verb), Some("wait"));
        // `w` waits, and says for what.
        run(&mut editor, "answer-third", Args::NONE).0.unwrap();
        assert!(editor.prompt().is_none());
        let Some(oso_core::minibuffer::Outcome::Run(name)) = editor.take_prompt_outcome() else {
            panic!("w runs nothing");
        };
        let (_, effects) = run(&mut editor, name, Args::NONE);
        assert!(!effects.exit);
        assert!(editor.quit_when_idle());
        assert_eq!(
            echo(&editor),
            "Quitting when idle: 1 turn and 1 job under way; C-x C-c n cancels"
        );
        // A job that ends leaves the turn to wait for.
        editor.set_terminal_job(job, false);
        assert_eq!(editor.busy_terminals().count(), 1);
    }

    #[test]
    fn a_native_sessions_turn_holds_an_exit_as_a_terminals_does() {
        let mut editor = editor("");
        let native = editor.add_native_session_buffer("*claude: notes*");
        editor.set_running(native, true);
        editor.set_session_turn(native, true);
        let (result, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(!effects.exit, "the turn would end with oso");
        assert_eq!(
            editor.prompt().expect("a question").label(),
            "a turn is under way in *claude: notes*; exit anyway? (y, n or w)"
        );
        run(&mut editor, "keyboard-quit", Args::NONE).0.unwrap();
        // Idle, it holds nothing: its conversation is kept by Claude Code.
        editor.set_session_turn(native, false);
        let (_, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
        assert!(effects.exit);
        // A native session is no terminal: the terminals that end are counted apart.
        let mut editor = editor_with_a_native_turn_and_a_shell();
        run(&mut editor, "save-buffers-kill-terminal", Args::NONE)
            .0
            .unwrap();
        assert_eq!(
            editor.prompt().expect("a question").label(),
            "a turn is under way in *claude: notes*, and 1 more terminal ends; exit anyway? \
             (y, n or w)"
        );
        run(&mut editor, "answer-third", Args::NONE).0.unwrap();
        let Some(oso_core::minibuffer::Outcome::Run(name)) = editor.take_prompt_outcome() else {
            panic!("w runs nothing");
        };
        run(&mut editor, name, Args::NONE).0.unwrap();
        assert_eq!(
            echo(&editor),
            "Quitting when idle: 1 turn under way; C-x C-c n cancels"
        );
    }

    /// An editor with a native session's turn under way and an idle shell.
    fn editor_with_a_native_turn_and_a_shell() -> oso_core::editor::Editor {
        let mut editor = editor("");
        let native = editor.add_native_session_buffer("*claude: notes*");
        let shell = editor.add_terminal_buffer("*terminal*");
        for id in [native, shell] {
            editor.set_running(id, true);
        }
        editor.set_session_turn(native, true);
        editor
    }

    #[test]
    fn c_g_or_another_exit_stops_the_wait() {
        let (mut editor, _) = busy_editor();
        run(&mut editor, "quit-when-idle", Args::NONE).0.unwrap();
        assert!(editor.quit_when_idle());
        run(&mut editor, "keyboard-quit", Args::NONE).0.unwrap();
        assert!(!editor.quit_when_idle());
        assert_eq!(echo(&editor), "Quit when idle cancelled");
        // `C-x C-c` while it waits asks again, waiting no more unless `w` says so.
        run(&mut editor, "quit-when-idle", Args::NONE).0.unwrap();
        run(&mut editor, "save-buffers-kill-terminal", Args::NONE)
            .0
            .unwrap();
        assert!(!editor.quit_when_idle());
        assert!(editor.prompt().is_some());
    }

    #[test]
    fn c_g_another_exit_or_a_quit_when_idle_stops_a_restart_that_waits() {
        let mut editor = editor("");
        // The host waits for the native sessions (ADR 0165, part 4b).
        editor.set_restart_when_idle(true);
        run(&mut editor, "keyboard-quit", Args::NONE).0.unwrap();
        assert!(!editor.restart_when_idle());
        assert_eq!(echo(&editor), "Restart when idle cancelled");
        // With nothing waiting, `C-g` says only "Quit".
        run(&mut editor, "keyboard-quit", Args::NONE).0.unwrap();
        assert_eq!(echo(&editor), "Quit");
        editor.set_restart_when_idle(true);
        run(&mut editor, "save-buffers-kill-terminal", Args::NONE)
            .0
            .unwrap();
        assert!(!editor.restart_when_idle());
        let (mut editor, _) = busy_editor();
        editor.set_restart_when_idle(true);
        run(&mut editor, "quit-when-idle", Args::NONE).0.unwrap();
        assert!(!editor.restart_when_idle());
        assert!(editor.quit_when_idle());
    }

    #[test]
    fn many_busy_terminals_are_named_up_to_three() {
        let mut editor = editor("");
        for _ in 0..5 {
            let id = editor.add_terminal_buffer("*terminal*");
            editor.set_running(id, true);
            editor.set_terminal_job(id, true);
        }
        run(&mut editor, "save-buffers-kill-terminal", Args::NONE)
            .0
            .unwrap();
        assert_eq!(
            editor.prompt().unwrap().label(),
            "jobs run in *terminal*, *terminal*<2>, *terminal*<3> and 2 more; exit anyway? \
             (y, n or w)"
        );
    }

    #[test]
    fn an_exit_names_the_flutter_apps_that_run() {
        let mut editor = editor("");
        let label = |editor: &mut oso_core::editor::Editor| {
            run(editor, "save-buffers-kill-terminal", Args::NONE)
                .0
                .unwrap();
            editor.prompt().unwrap().label().to_owned()
        };
        for name in ["*flutter: a*", "*flutter: b*"] {
            let log = editor.add_flutter_log(name);
            editor.set_flutter_running(log, true);
        }
        assert_eq!(
            label(&mut editor),
            "2 Flutter apps run in *flutter: a*, *flutter: b*; exit anyway? (y, n or w)"
        );
    }

    #[test]
    fn an_exit_names_the_programs_that_are_debugged() {
        let mut editor = editor("");
        let output = editor.add_debug_output(std::path::Path::new("/p/shop"));
        editor.set_debugging(output, true);
        (run(&mut editor, "save-buffers-kill-terminal", Args::NONE).0).unwrap();
        assert_eq!(
            editor.prompt().unwrap().label(),
            "1 program is debugged in *debug output: shop*; exit anyway? (y or n)"
        );
    }

    #[test]
    fn a_confirmed_exit_goes_whatever_runs() {
        let (mut editor, _) = busy_editor();
        let (_, effects) = run_confirmed(&mut editor, "save-buffers-kill-terminal");
        assert!(effects.exit);
    }

    #[test]
    fn keyboard_quit_closes_the_innermost_prompt_and_runs_nothing() {
        let mut editor = editor("");
        editor.ask("First?", "keyboard-quit").unwrap();
        editor.ask("Second?", "keyboard-quit").unwrap();
        assert_eq!(editor.prompt().unwrap().label(), "[2] Second? (y or n)");
        let (_, effects) = run(&mut editor, "keyboard-quit", Args::NONE);
        assert!(effects.redraw);
        assert_eq!(editor.prompt().unwrap().label(), "First? (y or n)");
        assert!(editor.take_prompt_outcome().is_none());
        run(&mut editor, "keyboard-quit", Args::NONE).0.unwrap();
        assert!(editor.prompt().is_none());
    }
}
