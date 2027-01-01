//! Running a project's builds and tests, and going to their errors (ADR 0361): `compile` runs a
//! command read in a prompt at the project's root, `recompile` runs it again, and `next-error`
//! goes to the places in files that it named. They only ask, but for the moves in the run's
//! buffer: the host runs the command as an `M-&`'s, and finds the files on a thread.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host through
//! the editor.
//!
//! - Each is `Person`: the agent channel never runs one, nor reads what one wrote.
//! - The command is the person's string, whole, as `M-!`'s is.

use std::sync::Arc;

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, RunRequest, TestsAsked};
use oso_core::minibuffer::{KeyAnswer, PromptId};
use oso_core::selection::SelectionSet;

use super::agent_sessions::SEND_LIST;
use super::shell_command::{PLACE_CELLS, read};

/// The command that runs the tests at each save.
const ON_SAVE: &str = "run-on-save-mode";
/// Said in `compile`'s prompt where the project's own files are not read, as it is not trusted.
const TRUST_LISTS_MORE: &str = "M-x trust-project lists more";
/// The command that reads what to run, whose prompt the host opens for `C-u recompile`.
pub(crate) const COMPILE: &str = "compile";
/// What `y` to another command's question runs.
pub(crate) const REPLACE: &str = "compile-stop-running";
/// The command that both keys of the question about unsaved files run.
pub(crate) const UNSAVED: &str = "compile-answer-unsaved";
/// The answers of that question, in the order it shows them.
pub(crate) const UNSAVED_ANSWERS: &[KeyAnswer] = &[
    KeyAnswer {
        key: 'y',
        chip: " y ",
        verb: "save and run",
    },
    KeyAnswer {
        key: 'n',
        chip: " n ",
        verb: "run as saved",
    },
];
/// The command the prompt of the files that have one name runs.
pub(crate) const PICK: &str = "compile-pick-file";
/// The command the list of a run's errors runs.
pub(crate) const LISTED: &str = "run-go-to-listed";
/// The command that reads which session gets a run, whose prompt the host opens for `run-send`.
pub(crate) const SEND_TO: &str = "run-send-to";

pub const COMMANDS: &[Command] = &[
    Command {
        name: COMPILE,
        doc: "Run a command read in a prompt, such as `just ci`, at the root of this buffer's project, and find the places in files that it names.\n\nIt runs as `$SHELL -c COMMAND` in the background, with no standard input, and its output goes to `*run: NAME*`, shown beside. The prompt lists the commands that ran here before, the last one first, which an empty answer runs. What you type runs as you typed it: a row runs only when nothing is typed or you moved to it. In a project you trust, the commands its own files name come below: the recipes of a justfile, the targets of a makefile, the scripts of `package.json`, and the build and tests of cargo, go and swift. `M-p` brings back the commands of every project. `next-error` goes to its errors one by one, one for a failure however many calls led to it, `recompile` runs it again, and `kill-compilation` stops it. It takes files as they are on disk, so if some of the project have unsaved edits it asks once: `y` saves them all and then runs, `n` runs with what is on disk, and `C-g` runs nothing. If a file cannot be saved, nothing runs.\n\nOne run goes on for a project, a worktree having its own, and at most 4 in all. The same command again stops the one before first; another asks. In a session's buffer it runs in the session's directory. Agents never read what it wrote.\n\nWith a prefix argument, such as `C-u`, it runs in this buffer's own directory.",
        args: ArgSpec::Text {
            prompt: "Run: ",
            history: "compile",
        },
        reach: Reach::Person,
        run: compile,
        state: None,
    },
    Command {
        name: REPLACE,
        doc: "Stop the run that goes on for this project, and run the command that waits.\n\nWhat `y` to `compile`'s question runs.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: replace,
        state: None,
    },
    Command {
        name: UNSAVED,
        doc: "Save the project's unsaved files before the command that waits for them, or run it with what is on disk.\n\nWhat `y` and `n` to the question before a run do. Run otherwise, it does nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: unsaved,
        state: None,
    },
    Command {
        name: PICK,
        doc: "Open the file picked among those that have the name a run's output gives.\n\nA tool may name a file with no directory. When several of the project's files have that name, `next-error` and `RET` offer them in a prompt whose answer runs this, and the one picked opens at once next time. `C-u RET` on the name in the run's output offers them again. Run otherwise, it opens nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: pick,
        state: None,
    },
    Command {
        name: "recompile",
        doc: "Run again the last command that `compile` ran for this buffer's project, where it ran.\n\nIf it still runs, it is stopped first. Unsaved files are asked about as `compile` does. With none yet, it asks for one. With a prefix argument, such as `C-u`, edit the command first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: recompile,
        state: None,
    },
    Command {
        name: "run-test-at-point",
        doc: "Run the test at the cursor, of a Rust, Go, Python, Ruby, JavaScript or Dart file.\n\n`cargo test` or `go test` runs it, or the `.venv/bin/python` of the project: with `pytest` if that has it, else with `unittest`. Ruby's run by `rspec` or `ruby`, through `bundle exec` where there is a `Gemfile.lock`. JavaScript's and TypeScript's run by what the `test` script of `package.json` is: `node --test`, or `vitest` or `jest` from the project's `node_modules/.bin`. Dart's run by the `dart` or `flutter` of the SDK that its server uses, which may get the package's dependencies first.\n\nWith the cursor in no test, the one above it runs, and with none above, the test command that ran last in this project. What ran is named as it ends. An ignored test does not run, and oso says so.\n\noso finds the command by reading the project's files, so it runs only in a project you trust. The first time in a project the command shows in a prompt, and `RET` runs it. With a prefix argument, such as `C-u`, it always shows first. `recompile` runs it again, and `next-error` goes to the failures.\n\nIn a justfile or a makefile it runs the recipe or the target at the cursor, one that `compile` lists there, with `just` or `make`. Each shows its command the first time. Between two of them nothing runs.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: test_at_point,
        state: None,
    },
    Command {
        name: "run-test-file",
        doc: "Run the tests of this file, a Rust, Go, Python, Ruby, JavaScript or Dart one.\n\nIn Rust the tests of the file's module run, those of the modules in it too, and of another module whose path ends in the same words: `a::` also runs `ba::x`. As `run-test-at-point`, it runs only in a project you trust, and shows the command the first time.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: test_file,
        state: None,
    },
    Command {
        name: "run-test-all",
        doc: "Run all of the tests of this file's project: of the whole Cargo workspace, of the Go module, or of the Python, Ruby, Node or Dart project.\n\nA test program that fails does not keep the others from running. As `run-test-at-point`, it runs only in a project you trust, and shows the command the first time.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: test_all,
        state: None,
    },
    Command {
        name: ON_SAVE,
        doc: "Run this project's last tests again at each save, or no more.\n\nWhile it is on, each file of the project that you save runs the test command that ran last there, as `run-test-at-point` and the others made it: nothing new is chosen, and a command you typed is never run. The header says `tests on save`. Files saved together run it once, and a save during such a run starts it anew. While another file of the project has unsaved edits, or another command runs there, nothing runs, and the echo area says why. An agent's save runs nothing.\n\nIt needs a project you trust, where a test command ran since oso started. It is off again when oso ends or restarts, and when you take the trust back. What runs is the project as it is on disk, with what an agent wrote there. With a prefix argument, turn it on if it is positive, and else off.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: on_save,
        state: Some(tests_on_save),
    },
    Command {
        name: "kill-compilation",
        doc: "Stop the run that goes on for this buffer's project.\n\nIts process group gets `SIGTERM`, and `SIGKILL` 5 seconds later, or at once when you ask again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: kill,
        state: None,
    },
    Command {
        name: "run-show",
        doc: "Show in another window what the last run of this buffer's project wrote.\n\nIt keeps its last 8 MiB, never on disk. There `n` and `p` go by the lines that name a place in a file, `RET` opens it, `C-u RET` asks again which of the files of one name it is, `g` runs again, `C-c C-k` stops the run, and `q` closes the window, and the run goes on.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show,
        state: None,
    },
    Command {
        name: "run-toggle-output",
        doc: "Show all that a run of tests wrote in place of the tests that failed, or those again.\n\nAs tests end, `*tests: NAME*` takes the output's place in its window: how many failed and passed, and of each that failed its name, its place and why. A failure opens it if you are in that project; tests that all passed open nothing. There `n` and `p` go by the tests, and the code beside follows; `RET` goes to the code, `g` runs them again, and `q` closes the window and puts the code back where it was. The output shows at the test the cursor is at.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle,
        state: None,
    },
    Command {
        name: "run-send",
        doc: "Give the last run of this buffer's project to a session, with your next message there.\n\nIt asks which session, shows it, and the run stands in its conversation: after tests how many failed and passed, and those that failed, after another run its errors, and if it named none what it wrote. Nothing is sent by itself. The row under your text says that the run goes, `d` on its lines takes it out, and `+` puts it in. One that may hold a secret waits for that `+`. Of a long output the first 4 KiB and the last 20 KiB go.\n\nA run that goes on cannot be sent, nor one whose command a secret was yanked into. A session in a terminal is refused, as a run waits only in a composer of oso's. Agents never ask for a run.\n\nWith a prefix argument, such as `C-u`, all that the run wrote goes.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: send,
        state: None,
    },
    Command {
        name: SEND_TO,
        doc: "Give the run that waits to a session, read with completion.\n\nWhat `run-send` asks. Run otherwise, it does nothing.",
        args: ArgSpec::Listed {
            list: SEND_LIST,
            prompt: "Send run to session:",
            history: "session",
        },
        reach: Reach::Person,
        run: send_to,
        state: None,
    },
    Command {
        name: "next-error",
        doc: "Go to the next error of the last run of this buffer's project, in its file.\n\nWarnings and notes are passed over, and so is an error whose file is not in the project. In a buffer of a project with no run, it goes by the run started last. The run's buffer, where it shows, follows. `xref-go-back` goes back. With a numeric argument, go that many errors on, or back if it is negative.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: next_error,
        state: None,
    },
    Command {
        name: "previous-error",
        doc: "Go to the previous error of the last run of this buffer's project, in its file.\n\nWith a numeric argument, go that many errors back.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: previous_error,
        state: None,
    },
    Command {
        name: "next-error-or-diagnostic",
        doc: "Go to the next error of this project's last run if it failed, else to the next diagnostic.\n\nA run that failed and named an error leads, as `next-error` goes by it, until a run of the project passes or a diagnostic is picked in the list of `lsp-diagnostics`. While a command runs, the diagnostics lead. For them it does what `lsp-next-diagnostic` does. With a numeric argument, go that many errors on; for diagnostics it changes nothing.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: next_of_either,
        state: None,
    },
    Command {
        name: "previous-error-or-diagnostic",
        doc: "Go to the previous error of this project's last run if it failed, else to the previous diagnostic.\n\nIt chooses between them as `next-error-or-diagnostic` does. With a numeric argument, go that many errors back.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: previous_of_either,
        state: None,
    },
    Command {
        name: "first-error",
        doc: "Go to the first error of the last run of this buffer's project, in its file.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: first_error,
        state: None,
    },
    Command {
        name: "run-list-errors",
        doc: "List the errors and warnings of the last run of this buffer's project, and go to the one picked.\n\nErrors come first, one for a failure, then warnings, each as `path:line: message`, with its file beside. Those whose file is not in the project are left out. A name that several files have gives a row for each. `RET` goes there, and `next-error` goes on from it. In a buffer of a project with no run, it lists the run started last. Agents never see the list.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list,
        state: None,
    },
    Command {
        name: LISTED,
        doc: "Go to the error that the list of `run-list-errors` took.\n\nWhat `RET` in that list runs.",
        args: ArgSpec::Xref,
        reach: Reach::Person,
        run: listed,
        state: None,
    },
    Command {
        name: "compile-goto-error",
        doc: "Open the file that this line of a run's output names, at its line.\n\nIt takes the place at the cursor, else the line's first. The file opens in another window if there is one, and `next-error` goes on from here. One outside the project opens too, and the echo area says so.\n\nWhen several of the project's files have the name, it asks which one, and takes that one from then on. With a prefix argument, such as `C-u`, it asks again, and the new one takes its place.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: goto_error,
        state: None,
    },
    Command {
        name: "compilation-next-error",
        doc: "Go to the next line of this run's output that names a place in a file, a warning's too.\n\nIn a run's failed tests, go to the next one, whose place the code beside shows.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: next_line,
        state: None,
    },
    Command {
        name: "compilation-previous-error",
        doc: "Go to the previous line of this run's output that names a place in a file, a warning's too.\n\nIn a run's failed tests, go to the previous one, whose place the code beside shows.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: previous_line,
        state: None,
    },
];

/// The label of `compile`'s prompt, which names where the command runs: the root, or with
/// `prefix` the buffer's own directory.
pub(crate) fn prompt_label(editor: &Editor, name: &str, prefix: bool) -> Option<String> {
    if name != COMPILE {
        return None;
    }
    let buffer = editor.tiled().0.buffer();
    let directory = if prefix {
        editor.process_directory(buffer)
    } else {
        editor.run_root(buffer)
    };
    let shown = super::shown_place(&directory, editor.home(), PLACE_CELLS);
    Some(format!("Run in {shown}: "))
}

/// What an empty answer to `compile` runs: the root's last command, unless a secret was yanked
/// into it.
pub(crate) fn prompt_default(editor: &Editor, name: &str) -> Option<String> {
    if name != COMPILE {
        return None;
    }
    let root = editor.run_root(editor.tiled().0.buffer());
    let (_, command, secret) = editor.run_command(&root)?;
    (!secret).then(|| command.to_owned())
}

/// The rows of `compile`'s prompt: the commands that ran for the root, the newest first. There are
/// none unless the first is the one that an empty answer runs, which the list selects in its place,
/// and none while a buffer that may hold secrets shows, as no history is read then.
pub(crate) fn prompt_rows(editor: &Editor, name: &str) -> Option<Arc<[Candidate]>> {
    let last = prompt_default(editor, name)?;
    let root = editor.run_root(editor.tiled().0.buffer());
    let commands = editor.run_commands(&root);
    (commands.first() == Some(&last) && !editor.shows_secret()).then(|| {
        (commands.iter())
            .map(|command| Candidate::new(command.as_str(), "", ""))
            .collect()
    })
}

/// Asks the host for what the project's files offer in `prompt`, if the person trusts the project,
/// and the prompt lists the last command or there is none: an empty answer runs that one still.
/// In a project that is not trusted it says what would list more, until the next key.
pub(crate) fn prompt_opened(editor: &mut Editor, prompt: PromptId) {
    let buffer = editor.tiled().0.buffer();
    let root = editor.run_root(buffer);
    let listed = prompt_rows(editor, COMPILE).is_some() || editor.run_command(&root).is_none();
    if !listed || editor.shows_secret() {
        return;
    }
    if editor.is_trusted_root(&root) {
        editor.request_run(RunRequest::Offer { buffer, prompt });
    } else if editor.is_project_root(&root) && editor.trust_list().is_some() {
        editor.prompt_says(TRUST_LISTS_MORE);
    }
}

fn compile(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let Some(command) = read(ctx)? else {
        return Ok(());
    };
    let request = RunRequest::Compile {
        buffer: ctx.editor.tiled().0.buffer(),
        command,
        here: args.raw().is_some(),
        secret: ctx.answer_secret(),
        row: ctx.editor.take_run_row(),
    };
    ctx.editor.request_run(request);
    Ok(())
}

fn replace(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_run(RunRequest::Replace);
    Ok(())
}

/// The key of the question about unsaved files: nothing, run otherwise.
fn unsaved(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let save = match ctx.key_char().filter(|_| ctx.confirmed()) {
        Some('y') => true,
        Some('n') => false,
        _ => return Ok(()),
    };
    ctx.editor.request_run(RunRequest::Unsaved { save });
    Ok(())
}

/// The file picked in the prompt the host opened: nothing, run otherwise, as only that prompt
/// gives an answer.
fn pick(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let picked = match ctx.answer() {
        Some(picked) if !picked.is_empty() => picked.to_owned(),
        _ => return Err(CommandError::new("No file picked")),
    };
    ctx.editor.request_run(RunRequest::Pick(picked));
    Ok(())
}

fn recompile(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let edit = args.raw().is_some();
    ask(ctx, |buffer| RunRequest::Again { buffer, edit })
}

fn on_save(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let on = super::minor_mode_on(args, tests_on_save(ctx.editor));
    ask(ctx, |buffer| RunRequest::OnSave { buffer, on })
}

/// Whether a save runs the tests of the project here, for the menu's `[x]`.
fn tests_on_save(editor: &Editor) -> bool {
    editor.tests_on_save_for(editor.window().buffer())
}

fn test(ctx: &mut Ctx<'_>, args: Args, which: TestsAsked) -> Result<(), CommandError> {
    let show = args.raw().is_some();
    ask(ctx, |buffer| RunRequest::Test {
        buffer,
        which,
        show,
    })
}

fn test_at_point(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    test(ctx, args, TestsAsked::AtPoint)
}

fn test_file(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    test(ctx, args, TestsAsked::File)
}

fn test_all(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    test(ctx, args, TestsAsked::All)
}

fn kill(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| RunRequest::Kill { buffer })
}

fn show(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| RunRequest::Show { buffer })
}

fn send(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let whole = args.raw().is_some();
    ask(ctx, |buffer| RunRequest::Send { buffer, whole })
}

fn send_to(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let session = match ctx.answer() {
        Some(session) if !session.is_empty() => session.to_owned(),
        _ => return Err(CommandError::new("No session")),
    };
    ctx.editor.request_run(RunRequest::SendTo(session));
    Ok(())
}

fn toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    run_here(ctx)?;
    let window = ctx.editor.window().id();
    ctx.editor.request_run(RunRequest::Turn { window });
    Ok(())
}

fn list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| RunRequest::List { buffer })
}

fn listed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_run(RunRequest::Listed);
    Ok(())
}

fn next_error(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let count = args.count();
    ask(ctx, |buffer| RunRequest::Step { buffer, count })
}

fn previous_error(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let count = args.count().saturating_neg();
    ask(ctx, |buffer| RunRequest::Step { buffer, count })
}

fn next_of_either(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    if leads(ctx) {
        return next_error(ctx, args);
    }
    super::lsp::to_diagnostic(ctx, true)
}

fn previous_of_either(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    if leads(ctx) {
        return previous_error(ctx, args);
    }
    super::lsp::to_diagnostic(ctx, false)
}

/// Whether the last run of the selected window's project failed, and leads.
fn leads(ctx: &Ctx<'_>) -> bool {
    let buffer = ctx.editor.window().buffer();
    ctx.editor.leading_run(buffer).is_some()
}

fn first_error(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, |buffer| RunRequest::First { buffer })
}

/// Asks the host for what `request` makes of the selected window's buffer.
fn ask(
    ctx: &mut Ctx<'_>,
    request: impl FnOnce(BufferId) -> RunRequest,
) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_run(request(buffer));
    Ok(())
}

/// The run's buffer in the selected window, or that of its failed tests, and the cursor's offset.
fn run_here(ctx: &Ctx<'_>) -> Result<(BufferId, usize), CommandError> {
    super::not_in_prompt(ctx)?;
    let (window, buffer) = ctx.editor.current();
    if !matches!(buffer.mode(), Mode::Run | Mode::Tests) {
        return Err(CommandError::new("Not in a run's output"));
    }
    Ok((window.buffer(), window.selections.primary().cursor))
}

fn goto_error(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let (run, cursor) = run_here(ctx)?;
    let (run, place) = if ctx.editor.current().1.mode() == Mode::Tests {
        let place = (ctx.editor.run_failure_at(run, cursor))
            .and_then(|at| ctx.editor.run_failure(run, at)?.place)
            .ok_or(CommandError::new("This test told no place in a file"))?;
        (ctx.editor.run_output(run).unwrap_or(run), place)
    } else {
        let place = (ctx.editor.run_place_at(run, cursor))
            .ok_or(CommandError::new("This line names no place in a file"))?;
        (run, place)
    };
    ctx.editor.request_run(RunRequest::Visit {
        run,
        place,
        again: args.raw().is_some(),
    });
    Ok(())
}

fn next_line(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    go_by_lines(ctx, true)
}

fn previous_line(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    go_by_lines(ctx, false)
}

fn go_by_lines(ctx: &mut Ctx<'_>, forward: bool) -> Result<(), CommandError> {
    let (run, cursor) = run_here(ctx)?;
    if ctx.editor.current().1.mode() == Mode::Tests {
        return go_by_tests(ctx, run, cursor, forward);
    }
    let to =
        (ctx.editor.run_place_near(run, cursor, forward)).ok_or(CommandError::new(if forward {
            "No later place"
        } else {
            "No earlier place"
        }))?;
    ctx.editor.current_mut().0.selections = SelectionSet::new(to);
    ctx.request_redraw();
    Ok(())
}

fn go_by_tests(
    ctx: &mut Ctx<'_>,
    view: BufferId,
    cursor: usize,
    forward: bool,
) -> Result<(), CommandError> {
    let start = |at: usize| Some(ctx.editor.run_failure(view, at)?.start);
    let to = ctx.editor.run_failure_at(view, cursor).and_then(|at| {
        // Above them all the first is the next one.
        let here = start(at)?;
        match forward {
            true if here > cursor => Some(here),
            true => start(at + 1),
            false => start(at.checked_sub(1)?),
        }
    });
    let to = to.ok_or(CommandError::new(if forward {
        "No later test that failed"
    } else {
        "No earlier test that failed"
    }))?;
    ctx.editor.current_mut().0.selections = SelectionSet::new(to);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
#[path = "runs/tests.rs"]
mod tests;
