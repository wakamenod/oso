//! Copy mode's commands (ADR 0203), as ghostel's: freezing a terminal's screen and scrollback
//! into its copy, from its cursor, with the mark set, or at the prompt before, and going back
//! from it, which the host carries out; and in the copy, `C-a` to a prompt's input and moving
//! between prompts, by the marks the host gave the copy (OSC 133's).
//!
//! Must not depend on: winit, the GPU, `bindings` or the host's terminals; a command asks the
//! host through `Editor::request_terminal`.
//!
//! Entering and leaving are `Person`, as every mode switch of a terminal is (ADR 0120); moving
//! in the copy is `Look`, and moving between prompts is `Person`, as from a terminal it enters
//! copy mode.

use std::ops::Range;

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{CopyAt, TerminalRequest};
use oso_core::key::{Key, KeyPress, Modifiers, NamedKey};
use oso_core::kill::Direction;
use oso_core::motion;

use super::in_terminal;
use crate::commands::motion::move_cursors;

/// Copy mode's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "terminal-semi-char-mode",
        doc: "Go back to the live terminal in semi-char mode, from its copy.\n\nIn a terminal already in semi-char mode, it opens an agent's question that waits for you, as `request-go` does; with none, nothing changes.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: semi_char_mode,
        state: None,
    },
    Command {
        name: "terminal-copy-mode",
        doc: "Freeze the terminal's screen and scrollback into a read-only copy, shown in its place, or go back from the copy.\n\nEvery text command works in the copy: search, jumps, the region and `M-w`. Its long lines wrapped on the screen are one line there, with their trailing spaces dropped. The program keeps running, and its output shows once you go back. `q`, `C-g`, `C-c C-t` and `C-c C-j` go back; `M-w` copies the region and goes back; `RET` and a key that types a character go back and send it to the program. `C-a` goes to a prompt's input and `C-c M-p` and `C-c M-n` between prompts, where the shell marks them (OSC 133). From the floating terminal, the copy shows in the window beneath. On the alternate screen of a full-screen program, the copy holds that screen only. At most 64 MiB of the newest rows are copied.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_mode,
        state: None,
    },
    Command {
        name: "terminal-copy-mode-set-mark",
        doc: "Enter copy mode with the mark set and active at the terminal's cursor, as `C-SPC` there.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_mode_set_mark,
        state: None,
    },
    Command {
        name: "terminal-copy-mode-search",
        doc: "Enter copy mode and search the terminal's lines there with `consult-line`, as `C-s` in a terminal.\n\n`RET` goes to the line picked and stays in the copy; `C-g` gives the search up and goes back to the terminal.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_mode_search,
        state: None,
    },
    Command {
        name: "terminal-copy-mode-exit",
        doc: "Go back from a terminal's copy to the live terminal, at its bottom.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_mode_exit,
        state: None,
    },
    Command {
        name: "terminal-copy-mode-copy",
        doc: "Copy the region of a terminal's copy to the kill ring and the clipboard, and go back to the live terminal.\n\nWith no region active, it only goes back.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_mode_copy,
        state: None,
    },
    Command {
        name: "terminal-copy-mode-exit-and-send",
        doc: "Go back from a terminal's copy to the live terminal, and send the program the key typed: its character, or `RET`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_mode_exit_and_send,
        state: None,
    },
    Command {
        name: "terminal-copy-beginning-of-input-or-line",
        doc: "In a terminal's copy, go to the start of the input on a prompt's line, else to the line's start.\n\nA prompt is where the shell marks one (OSC 133).",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: beginning_of_input_or_line,
        state: None,
    },
    Command {
        name: "terminal-previous-prompt",
        doc: "Go to the input of the prompt before point in a terminal's copy; in a terminal, enter copy mode there.\n\nA prompt is where the shell marks one (OSC 133); a shell that marks none has none to go to.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: previous_prompt,
        state: None,
    },
    Command {
        name: "terminal-next-prompt",
        doc: "Go to the input of the prompt after point in a terminal's copy.\n\nA prompt is where the shell marks one (OSC 133). In a live terminal, no prompt comes after its cursor.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: next_prompt,
        state: None,
    },
];

/// What a shell that marks no prompt leaves a copy with.
const NO_PROMPTS: &str = "No prompt is marked here: the shell marks none (OSC 133)";

/// Whether the selected buffer is a terminal's copy.
fn in_copy(ctx: &Ctx<'_>) -> bool {
    ctx.editor.current().1.mode() == Mode::TerminalCopy
}

/// Refuses a command outside a terminal's copy.
fn require_copy(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    if in_copy(ctx) {
        Ok(())
    } else {
        Err(CommandError::new("Not in a terminal's copy"))
    }
}

/// Asks the host for the selected terminal's copy, its point `at` there.
fn enter_copy(ctx: &mut Ctx<'_>, at: CopyAt) -> Result<(), CommandError> {
    in_terminal(ctx)?;
    ctx.editor
        .request_terminal(TerminalRequest::CopyMode { at });
    ctx.request_redraw();
    Ok(())
}

/// Asks the host to go back from the copy, then to send `keys`.
fn leave_copy(ctx: &mut Ctx<'_>, keys: Vec<KeyPress>) {
    ctx.editor
        .request_terminal(TerminalRequest::LeaveCopyMode { keys });
    ctx.request_redraw();
}

fn semi_char_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if in_copy(ctx) {
        leave_copy(ctx, Vec::new());
        return Ok(());
    }
    in_terminal(ctx)?;
    // A terminal in char mode sends `C-c C-j` to its program: only `M-x` reaches here, in
    // semi-char mode, which this leaves as it is. An agent's question that waits opens instead,
    // as `⚠ Agent asks · C-c C-j` says (ADR 0315).
    if ctx.editor.waiting_prompts().is_empty() {
        return Ok(());
    }
    crate::commands::agent::request_go(ctx, Args::NONE)
}

fn copy_mode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if in_copy(ctx) {
        leave_copy(ctx, Vec::new());
        return Ok(());
    }
    enter_copy(ctx, CopyAt::Cursor)
}

fn copy_mode_set_mark(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    enter_copy(ctx, CopyAt::Mark)
}

fn copy_mode_search(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    enter_copy(ctx, CopyAt::Search)
}

fn copy_mode_exit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    require_copy(ctx)?;
    leave_copy(ctx, Vec::new());
    Ok(())
}

fn copy_mode_copy(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    require_copy(ctx)?;
    let set = &ctx.editor.window().selections;
    if set.mark_active().is_active() && set.iter().all(|selection| selection.mark.is_some()) {
        let ranges: Vec<Range<usize>> = set.iter().map(|selection| selection.range()).collect();
        ctx.editor.kill(ranges, Direction::Forward, true)?;
    }
    leave_copy(ctx, Vec::new());
    Ok(())
}

fn copy_mode_exit_and_send(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    require_copy(ctx)?;
    let typed = ctx.input();
    let keys = if typed.is_empty() {
        vec![KeyPress {
            modifiers: Modifiers::NONE,
            key: Key::Named(NamedKey::Return),
        }]
    } else {
        typed
            .chars()
            .filter_map(Key::char)
            .map(|key| KeyPress {
                modifiers: Modifiers::NONE,
                key,
            })
            .collect()
    };
    leave_copy(ctx, keys);
    Ok(())
}

/// The copy's prompts' inputs, in order: none for a shell that marks none.
fn prompts(ctx: &Ctx<'_>) -> Vec<usize> {
    let buffer = ctx.editor.current().1;
    buffer
        .copy_marks()
        .map(|marks| marks.prompts.clone())
        .unwrap_or_default()
}

fn beginning_of_input_or_line(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    require_copy(ctx)?;
    let prompts = prompts(ctx);
    let text = ctx.editor.current().1.text().clone();
    move_cursors(ctx, |display, selection| {
        let row = text.offset_to_point(selection.cursor).row;
        let line = text.line_start(row)..=text.line_end(row);
        match prompts.iter().find(|at| line.contains(at)) {
            Some(&input) => selection.move_to(input),
            None => motion::move_line_start(display, selection, 1),
        }
        Ok(())
    })
}

fn previous_prompt(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !in_copy(ctx) {
        return enter_copy(ctx, CopyAt::PreviousPrompt);
    }
    to_prompt(ctx, |prompts, at| {
        prompts.iter().rev().find(|&&input| input < at).copied()
    })
}

fn next_prompt(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !in_copy(ctx) {
        in_terminal(ctx)?;
        return Err(CommandError::new(
            "No prompt comes after the terminal's cursor",
        ));
    }
    to_prompt(ctx, |prompts, at| {
        prompts.iter().find(|&&input| input > at).copied()
    })
}

/// Moves each cursor to the prompt input `pick` finds from it, or says there is none.
fn to_prompt(
    ctx: &mut Ctx<'_>,
    pick: impl Fn(&[usize], usize) -> Option<usize>,
) -> Result<(), CommandError> {
    let prompts = prompts(ctx);
    if prompts.is_empty() {
        return Err(CommandError::new(NO_PROMPTS));
    }
    let mut none = false;
    move_cursors(ctx, |_, selection| {
        match pick(&prompts, selection.cursor) {
            Some(input) => selection.move_to(input),
            None => none = true,
        }
        Ok(())
    })?;
    if none {
        return Err(CommandError::new("No more prompts that way"));
    }
    Ok(())
}
