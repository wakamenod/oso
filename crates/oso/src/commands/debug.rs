//! The debugger (ADR 0371): breakpoints set and listed, a program started after the build before it,
//! its steps, its output and its end. They only ask: the host runs the build and the debug adapter.
//!
//! Must not depend on: processes, the file system or `bindings`.
//!
//! - Each is `Person`: no agent starts, steps or ends a program, sets a breakpoint, or learns of one.
//! - What may be a secret is given to no program: an adapter tells its arguments on.

use std::sync::Arc;

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::editor::{DebugPlace, DebugRequest, DebugStep, DebugStop, Editor};
use oso_core::minibuffer::{KeyAnswer, PromptId};

use super::shell_command::PLACE_CELLS;

/// The command that reads the program.
pub(crate) const DEBUG: &str = "debug";
/// The command that reads it for a start in a terminal.
pub(crate) const IN_TERMINAL: &str = "debug-in-terminal";
/// The command that takes the build, from the prompt that the host opens after it.
pub(crate) const BUILD: &str = "debug-build-first";
/// What `y` to the question about another session runs.
pub(crate) const REPLACE: &str = "debug-end-running";
/// The command that both keys of the question about the program's build run.
pub(crate) const MADE: &str = "debug-answer-built";
/// The command that reads a breakpoint's condition.
pub(crate) const CONDITION: &str = "debug-set-condition";
/// What stops a program besides breakpoints, which `debug-stop-at` completes over: the rows are given as oso
/// starts and with each change.
pub const STOPS_LIST: &str = "debug-stops";
/// The answers of that question, in the order it shows them.
pub(crate) const MADE_ANSWERS: &[KeyAnswer] = &[
    KeyAnswer {
        key: 'y',
        chip: " y ",
        verb: "stop at breakpoints",
    },
    KeyAnswer {
        key: 'n',
        chip: " n ",
        verb: "start without them",
    },
];

/// What is said of an answer that may hold a secret.
const SECRET: &str = "What may be secret is not given to a debugger";

/// What the list says where breakpoints go when oso ends.
const NOT_KEPT: &str = "Not kept: a newer oso wrote the breakpoints' file";

pub const COMMANDS: &[Command] = &[
    Command {
        name: DEBUG,
        doc: "Run a program of this buffer's project under the debugger: `lldb-dap`, for Rust, C, C++, Objective-C and Swift, `dlv` for Go, and debugpy for Python.\n\nIt asks for the program with its arguments, such as `target/debug/shop --port 0`, which no shell reads, and then for the build that makes it. A line that begins with `cargo run`, such as `cargo run --bin shop -- --port 0`, needs no build named: oso builds it with full debug information and debugs the program that cargo names. So does `cargo test --lib -- NAME`, for the one program of tests that it builds. In a project you trust, the prompt lists such a line for each of its Rust programs, those of this file's package first; `TAB` takes one to add arguments. A line that begins with `go run`, such as `go run ./cmd/shop --port 0`, is built by oso too, into a directory of its own. One that begins with `python`, such as `python main.py --port 0` or `python -m shop`, needs no build. The build runs first, as `compile` does, and the program starts only if it passed. It stops at the breakpoints that `debug-toggle-breakpoint` set. Where oso did not see the program built, it asks once whether it was built from the files as they are now, as breakpoints would stop at wrong lines otherwise.\n\nOnly in a project you trust, and only a program under its root. The variables of your shell are not passed to it. One goes on for a project, and two in all. Agents never see what it prints or where it stops.\n\nA line that `debug-in-terminal` started last runs in a terminal again; with a prefix argument, `C-u`, without one.",
        args: ArgSpec::Text {
            prompt: "Debug: ",
            history: "debug",
        },
        reach: Reach::Person,
        run: start,
        state: None,
    },
    Command {
        name: IN_TERMINAL,
        doc: "Run a program of this buffer's project under the debugger in a terminal of oso's, so that it can read keys and draw on the screen.\n\nIt asks as `debug` does, and the program starts in a terminal where its output would stand. You type there as in any terminal. Where the program stops, the cursor comes back to the code. Once it has ended, its last screen stays until the next start. oso remembers the line until it ends: `debug` starts it in a terminal too then, and with a prefix argument, `C-u`, without one.\n\nAt `C-c C-c` there the debugger stops the program, which does not get it, unless it reads single keys. A Python program gets it.\n\nFor Rust, C, C++, Objective-C and Swift on macOS only so far, for Python on Linux too, and not for tests. Agents never read this terminal. Closing it ends the program.",
        args: ArgSpec::Text {
            prompt: "Debug in a terminal: ",
            history: "debug",
        },
        reach: Reach::Person,
        run: start_in_terminal,
        state: None,
    },
    Command {
        name: "debug-test-at-point",
        doc: "Debug the test at the cursor of a Rust, Go or Python file.\n\nIt is the test that `run-test-at-point` would run: with the cursor in none, the one above it, and with none above, the test debugged last in this project. `cargo test --no-run`, or `go test -c`, builds it with full debug information, and the program that has it runs that test alone. A test of Python is run by pytest or unittest, with nothing built. It stops at the breakpoints that `debug-toggle-breakpoint` set, and at the failures that `debug-stop-at` turns on. A test marked `#[ignore]` runs too. As it ends, oso says whether it passed.\n\nOnly in a project you trust. The first time in a project the line shows in `debug`'s prompt, and `RET` debugs it. With a prefix argument, such as `C-u`, it always shows first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: test,
        state: None,
    },
    Command {
        name: BUILD,
        doc: "Build the program that waits to be debugged with a command, and then start it.\n\nWhat the second prompt of `debug` runs. An empty answer builds nothing. Run otherwise, it does nothing.",
        args: ArgSpec::Text {
            prompt: "Build first with (empty: no build): ",
            history: "compile",
        },
        reach: Reach::Person,
        run: build,
        state: None,
    },
    Command {
        name: MADE,
        doc: "Say whether the program that waits to be debugged was built from the files as they are now.\n\nWhat `y` and `n` to that question do: with `n` it starts, and stops at no breakpoint. Run otherwise, it does nothing.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: made,
        state: None,
    },
    Command {
        name: REPLACE,
        doc: "End the program that is debugged in this project, and start the one that waits.\n\nWhat `y` to `debug`'s question runs.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: replace,
        state: None,
    },
    Command {
        name: "debug-continue",
        doc: "Have the program under the debugger go on until a breakpoint or its end.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| go(ctx, DebugStep::Continue),
        state: None,
    },
    Command {
        name: "debug-next",
        doc: "Have the program under the debugger go on to the next line, over the calls on this one.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| go(ctx, DebugStep::Over),
        state: None,
    },
    Command {
        name: "debug-step",
        doc: "Have the program under the debugger go on to the next line, into a call on this one.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| go(ctx, DebugStep::Into),
        state: None,
    },
    Command {
        name: "debug-finish",
        doc: "Have the program under the debugger go on until this function returns.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| go(ctx, DebugStep::Out),
        state: None,
    },
    Command {
        name: "debug-pause",
        doc: "Stop the program under the debugger where it is.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| go(ctx, DebugStep::Pause),
        state: None,
    },
    Command {
        name: "debug-quit",
        doc: "End the program under the debugger, and the debugger.\n\nBoth are asked to end, and ended if they do not. Before the start, it gives the start up.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::Quit { buffer }),
        state: None,
    },
    Command {
        name: "debug-show-output",
        doc: "Show in another window what the program under the debugger printed, or the last one of this buffer's project.\n\nIt keeps its last 8 MiB, never on disk, and agents never read it. `q` closes the window, and the program goes on.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::ShowOutput { buffer }),
        state: None,
    },
    Command {
        name: "debug-show-window",
        doc: "Show the window of the program under the debugger beside the code: how it does, the calls that led to where it stands, and the variables of the one you look at.\n\nIt opens by itself at the first stop after a start, unless every other window shows a session, a terminal or a page: then this command puts it below the code. There `n`, `s`, `f` and `c` step, `RET` goes to a call, and opens or closes a value or the calls outside the project, `u` and `j` go to the caller and back, `e` and `x` ask for a value as `debug-look` and `debug-work-out` do, `t` lists the threads, `o` shows what the program printed, and `q` closes the window, and the program goes on. A value that changed since the last stop has a `*`. Agents never see it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::ShowWindow { buffer }),
        state: None,
    },
    Command {
        name: "debug-visit",
        doc: "Go to the call or the thread on this line of the debugger's window, or open or close the value, or the calls outside the project.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| on_row(ctx, |buffer, row| DebugRequest::Visit { buffer, row }),
        state: None,
    },
    Command {
        name: "debug-up",
        doc: "Look at the caller of the call you look at, in the program that stands under the debugger.\n\nIts line gets a grey band. The program stays where it stands, in yellow. Calls outside the project are passed over until you open them in the debugger's window.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::Climb { buffer, up: true }),
        state: None,
    },
    Command {
        name: "debug-down",
        doc: "Look at the call that the one you look at made: back from `debug-up`, towards where the program stands.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::Climb { buffer, up: false }),
        state: None,
    },
    Command {
        name: "debug-toggle-output",
        doc: "Show what the program printed in the place of the debugger's window, or that window again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::TurnOutput { buffer }),
        state: None,
    },
    Command {
        name: "debug-toggle-threads",
        doc: "Show the threads of the program that stands under the debugger, a row each in its window, or hide them.\n\n`RET` on one shows its calls and variables, and the steps are for it until the program stops again.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::TurnThreads { buffer }),
        state: None,
    },
    Command {
        name: "debug-toggle-line-values",
        doc: "Hide the values behind the lines of the code while a program stands under the debugger, or show them again.\n\nThe variables of the call you look at show dim behind the lines that declare them, `sum = 42`, and those that the line where the program stands names, behind that line too. A yellow `*` marks a value that changed since the last stop. Nothing of the program runs for them. They are on when oso starts. Agents never see them.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| {
            super::not_in_prompt(ctx)?;
            ctx.editor.request_debug(DebugRequest::TurnLineValues);
            Ok(())
        },
        state: None,
    },
    Command {
        name: "debug-look",
        doc: "Show the value of the name under the cursor, in the program that stands under the debugger.\n\nWith the cursor on `price` in `cart.price` it is that of `cart.price`; with text selected, that of the text. It only looks, and runs nothing of the program: what needs a call or a sum is for `debug-work-out`. The value gets a row below the variables in the debugger's window, and is looked at again at each stop. There `RET` opens it, and `d` takes it away. With no such window on the screen the value shows in the echo area. In a Rust program a way through a reference, such as `item.price`, is followed as LLDB writes it, `item->price`. Agents never see it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| ask(ctx, |buffer| DebugRequest::Look { buffer }),
        state: None,
    },
    Command {
        name: "debug-work-out",
        doc: "Work out an expression in the program that stands under the debugger, such as `total * 2`.\n\nThis can run the program's code and change what it holds. It is done once, by this key alone: at the next stop its row in the debugger's window is dim until `g` on it works it out again, and `d` takes it away. While it is worked out the program does not step; `debug-quit` ends one that hangs. LLDB reads an expression in a Rust program as C++, so sums, comparisons and plain functions work, and methods do not. What you type is not kept when oso ends or restarts, and does not go with `@variables`.",
        args: ArgSpec::Text {
            prompt: "Work out in the program: ",
            history: "debug-work-out",
        },
        reach: Reach::Person,
        run: work_out,
        state: None,
    },
    Command {
        name: "debug-ask-again",
        doc: "In the debugger's window, ask again for the value on this line that `debug-look` or `debug-work-out` asked for.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| on_row(ctx, |buffer, row| DebugRequest::AskAgain { buffer, row }),
        state: None,
    },
    Command {
        name: "debug-forget-value",
        doc: "In the debugger's window, take away the value on this line that `debug-look` or `debug-work-out` asked for.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: |ctx, _| on_row(ctx, |buffer, row| DebugRequest::Forget { buffer, row }),
        state: None,
    },
    Command {
        name: "debug-toggle-breakpoint",
        doc: "Set a breakpoint on this line, where a debugger is to stop, or take the one here away.\n\nIt shows as a dot at the left of the line, and goes with the line as you edit. With several cursors it sets one on each of their lines that has none, or takes them all away if each has one. A file that you close keeps its breakpoints, and so does oso when it ends, but for files that may hold secrets. If a file was changed while oso did not have it open, a breakpoint goes to its line where oso finds it nearby; else it stays at its number as a ring, and no program stops there.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: toggle,
        state: None,
    },
    Command {
        name: CONDITION,
        doc: "Stop on this line only if a condition holds, such as `i == 5`, or change the one it has.\n\nThe line gets a breakpoint if it has none, and the condition shows dim at its end. With several cursors it is for the line of each. An empty answer takes the condition away and leaves the breakpoint.\n\nThe debugger works it out in the program each time it passes there, which can run the program's code, as `debug-work-out` can, and slows a line that is passed often. In a Rust program LLDB reads it as C++. One that cannot be worked out stops the program, and the debugger's window says so. The condition is kept with the breakpoint when oso ends, in a file of your own. Agents never see it.",
        args: ArgSpec::Text {
            prompt: "Stop here only if: ",
            history: "debug-work-out",
        },
        reach: Reach::Person,
        run: set_condition,
        state: None,
    },
    Command {
        name: "debug-stop-at",
        doc: "Say what stops a program under the debugger besides breakpoints: read a kind in a prompt, and turn it on or off.\n\nThe kinds are panics of Rust and of Go, exceptions of Python that nothing catches, and the exceptions of C++, Objective-C and Swift where they are thrown, and each says whether it is on. When oso starts, those of Rust, Go and Python are on and the others are off.\n\nA panic stops the program before it unwinds, so its calls and values are still there, in Rust also if the program would catch it. In Go only one that ends the program does, and so do the fatal errors of its runtime. One of Python stops it where it is raised, before the program ends. The choice is for every project, counts at once in a program that runs, and is not kept when oso ends.",
        args: ArgSpec::Listed {
            list: STOPS_LIST,
            prompt: "Stop at (on or off): ",
            history: "debug-stop-at",
        },
        reach: Reach::Person,
        run: stop_at,
        state: None,
    },
    Command {
        name: "debug-list-breakpoints",
        doc: "List the breakpoints of this buffer's project in a buffer, those of files not open too.\n\nThere `RET` goes to one, `C-o` shows it beside, `d` takes it away, and `g` makes the list again. Files that may hold secrets are counted and not shown.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: list,
        state: None,
    },
    Command {
        name: "debug-delete-breakpoint",
        doc: "In a list of breakpoints, take away the one of the line at point.\n\nIts file may be closed, or gone.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: delete,
        state: None,
    },
];

/// The rows of [`STOPS_LIST`]: each kind, and whether it stops programs.
pub fn stop_rows(editor: &Editor) -> Arc<[Candidate]> {
    let row = |kind: DebugStop| {
        let on = editor.debug_stops().has(kind);
        Candidate::new(kind.name(), "", if on { "on" } else { "off" })
    };
    DebugStop::ALL.into_iter().map(row).collect()
}

/// The label of the prompt of `debug` or of `debug-in-terminal`, which names the project's root.
pub(crate) fn prompt_label(editor: &Editor, name: &str, prefix: bool) -> Option<String> {
    let how = match name {
        DEBUG if prefix => "Debug without a terminal",
        DEBUG => "Debug",
        IN_TERMINAL => "Debug in a terminal",
        _ => return None,
    };
    let root = editor.run_root(editor.tiled().0.buffer());
    let shown = super::shown_place(&root, editor.home(), PLACE_CELLS);
    Some(format!("{how} in {shown}: "))
}

/// Asks the host for the project's programs in `prompt`, if the person trusts the project.
pub(crate) fn prompt_opened(editor: &mut Editor, prompt: PromptId) {
    let buffer = editor.tiled().0.buffer();
    let root = editor.run_root(buffer);
    if !cfg!(windows) && !editor.shows_secret() && editor.is_trusted_root(&root) {
        editor.request_debug(DebugRequest::Offer { buffer, prompt });
    }
}

/// Fills `prompt` in with the condition of the breakpoint at the cursor, if it has one.
pub(crate) fn condition_prompt_opened(editor: &mut Editor, prompt: PromptId) {
    let condition = editor.breakpoint_condition_at_point().cloned();
    if let Some(condition) = condition {
        editor.fill_prompt(prompt, condition.as_str());
    }
}

/// With a prefix argument it starts without a terminal, and that is remembered.
fn start(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let place = match args.prefix() {
        Some(_) => DebugPlace::Output,
        None => DebugPlace::AsLast,
    };
    start_at(ctx, place)
}

fn start_in_terminal(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    start_at(ctx, DebugPlace::Terminal)
}

fn start_at(ctx: &mut Ctx<'_>, place: DebugPlace) -> Result<(), CommandError> {
    // First, so that what may be secret is refused as such on every system.
    let line = answer(ctx)?;
    if cfg!(windows) {
        return Err(CommandError::new(
            "The debugger is not supported on Windows yet",
        ));
    }
    if line.trim().is_empty() {
        return Err(CommandError::new("No program was named"));
    }
    let buffer = ctx.editor.tiled().0.buffer();
    ctx.editor.request_debug(DebugRequest::Start {
        buffer,
        line,
        place,
    });
    Ok(())
}

fn test(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let show = args.raw().is_some();
    ask(ctx, |buffer| DebugRequest::Test { buffer, show })
}

fn build(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let command = answer(ctx)?;
    ctx.editor.request_debug(DebugRequest::Build { command });
    Ok(())
}

/// What was typed in the prompt, unless it may hold a secret.
fn answer(ctx: &Ctx<'_>) -> Result<String, CommandError> {
    if ctx.answer_secret() {
        return Err(CommandError::new(SECRET));
    }
    Ok(ctx.answer().unwrap_or_default().to_owned())
}

/// The key of the question about the build: nothing, run otherwise.
fn made(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let made = match ctx.key_char().filter(|_| ctx.confirmed()) {
        Some('y') => true,
        Some('n') => false,
        _ => return Ok(()),
    };
    ctx.editor.request_debug(DebugRequest::Made(made));
    Ok(())
}

fn replace(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_debug(DebugRequest::Replace);
    Ok(())
}

fn go(ctx: &mut Ctx<'_>, by: DebugStep) -> Result<(), CommandError> {
    ask(ctx, |buffer| DebugRequest::Go { buffer, by })
}

fn ask(
    ctx: &mut Ctx<'_>,
    request: impl FnOnce(BufferId) -> DebugRequest,
) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_debug(request(buffer));
    Ok(())
}

fn work_out(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let text = answer(ctx)?;
    if text.trim().is_empty() {
        return Err(CommandError::new("No expression was typed"));
    }
    ask(ctx, |buffer| DebugRequest::WorkOut { buffer, text })
}

/// Asks for what a key does on a line of the debugger's window: nothing elsewhere.
fn on_row(
    ctx: &mut Ctx<'_>,
    request: impl FnOnce(BufferId, usize) -> DebugRequest,
) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let (window, shown) = ctx.editor.current();
    if shown.mode() != Mode::Debug {
        return Err(CommandError::new("Not in the debugger's window"));
    }
    let row = (shown.text())
        .offset_to_point(window.selections.primary().cursor)
        .row;
    let buffer = window.buffer();
    ctx.editor.request_debug(request(buffer, row));
    Ok(())
}

fn toggle(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.toggle_breakpoints().map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn set_condition(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let text = answer(ctx)?;
    super::not_in_prompt(ctx)?;
    (ctx.editor.set_breakpoint_conditions(&text)).map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}

fn stop_at(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let answer = answer(ctx)?;
    let kind = DebugStop::ALL
        .into_iter()
        .find(|kind| kind.name() == answer);
    let kind = kind.ok_or_else(|| CommandError::new("Pick one of the list"))?;
    let now = ctx.editor.turn_debug_stop(kind);
    ctx.editor.set_listed(STOPS_LIST, stop_rows(ctx.editor));
    let stops = if now { "stop" } else { "do not stop" };
    ctx.editor
        .echo(format!("Programs {stops} at {}", kind.name()));
    ctx.request_redraw();
    Ok(())
}

fn list(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.list_breakpoints().map_err(CommandError::new)?;
    if ctx.editor.breakpoints_are_not_kept() {
        ctx.editor.message(NOT_KEPT);
    }
    ctx.request_redraw();
    Ok(())
}

fn delete(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .delete_listed_breakpoint()
        .map_err(CommandError::new)?;
    ctx.request_redraw();
    Ok(())
}
