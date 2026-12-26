//! Shell commands (ADR 0261): `M-!` runs one and shows what it wrote, `C-u M-!` puts that in
//! at point, and `M-&` runs one in the background, its output streamed into a buffer. The
//! commands only ask: the host runs the person's shell, `$SHELL -c COMMAND`, on a thread of its
//! own, in the directory the buffer stands in, and never waits for it on the UI thread.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host
//! through the editor.
//!
//! - Each is `Person`: the agent channel never runs one, nor reads what one wrote.
//! - The command is the person's string, whole: oso adds nothing to it and quotes nothing.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, ShellCommandRequest};

/// The buffer `M-!`'s output goes in.
pub(crate) const OUTPUT_NAME: &str = "*Shell Command Output*";
/// The buffer `M-&`'s output goes in, unless a command runs there.
pub(crate) const ASYNC_NAME: &str = "*Async Shell Command*";
/// The most bytes of a command.
pub const MAX_COMMAND: usize = 64 * 1024;
/// The most characters of the directory a prompt names.
pub(super) const PLACE_CELLS: usize = 48;
/// The prompts' history, which `M-!` and `M-&` share, as Emacs's `shell-command-history`.
const HISTORY: &str = "shell-command";

pub const COMMANDS: &[Command] = &[
    Command {
        name: "shell-command",
        doc: "Run a shell command read in a prompt, in this buffer's directory, and show what it wrote (`M-!`).\n\nIt runs as `$SHELL -c COMMAND`, with no standard input, its standard error joined to its standard output, and oso keeps working meanwhile: the echo area counts the seconds, and `C-g` stops it. Output of one line is said in the echo area, and longer output is shown in `*Shell Command Output*` in another window. A failure says its exit code. A command that ends in `&` runs as `async-shell-command`.\n\nWith a prefix argument, such as `C-u`, the output goes in at each cursor instead, in one undo step.",
        args: ArgSpec::Text {
            prompt: "Shell command: ",
            history: HISTORY,
        },
        reach: Reach::Person,
        run: shell_command,
        state: None,
    },
    Command {
        name: "async-shell-command",
        doc: "Run a shell command read in a prompt in the background, in this buffer's directory, its output streamed into `*Async Shell Command*` in another window (`M-&`).\n\nIt runs as `$SHELL -c COMMAND`. While one runs there, another asks whether to use a new buffer. `C-c C-c` there interrupts it, and `C-x k` asks before ending it.",
        args: ArgSpec::Text {
            prompt: "Async shell command: ",
            history: HISTORY,
        },
        reach: Reach::Person,
        run: async_shell_command,
        state: None,
    },
    Command {
        name: "async-shell-command-new-buffer",
        doc: "Run the `M-&` that waits, as one runs in `*Async Shell Command*`, in a buffer of its own.\n\nWhat `y` to `M-&`'s question runs.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: new_buffer,
        state: None,
    },
    Command {
        name: "shell-command-interrupt",
        doc: "Interrupt the shell command that runs in this output buffer, as `C-c` in a terminal would (`C-c C-c`).\n\nIt sends `SIGINT` to the command's process group.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: interrupt,
        state: None,
    },
];

/// The label of the prompt of `name`, if it names where the command runs: `M-!`'s and `M-&`'s
/// say the directory, as Emacs's `shell-command-prompt-show-cwd` does.
pub(crate) fn prompt_label(editor: &Editor, name: &str) -> Option<String> {
    let what = match name {
        "shell-command" => "Shell command",
        "async-shell-command" => "Async shell command",
        _ => return None,
    };
    let directory = editor.process_directory(editor.tiled().0.buffer());
    let shown = super::shown_place(&directory, editor.home(), PLACE_CELLS);
    Some(format!("{what} in {shown}: "))
}

fn shell_command(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let Some(command) = read(ctx)? else {
        return Ok(());
    };
    let buffer = ctx.editor.tiled().0.buffer();
    // A command that ends in `&` runs in the background, without it, as Emacs's does.
    if let Some(command) = in_background(&command) {
        ctx.editor
            .request_shell_command(ShellCommandRequest::Async { buffer, command });
        return Ok(());
    }
    let places = match args.raw() {
        // Emacs's words, whatever makes it read-only.
        Some(_) => Some(
            (ctx.editor.hold_shell_places())
                .map_err(|_| CommandError::new("Buffer is read-only"))?,
        ),
        None => None,
    };
    ctx.editor.request_shell_command(ShellCommandRequest::Run {
        buffer,
        command,
        places,
    });
    Ok(())
}

fn async_shell_command(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let Some(command) = read(ctx)? else {
        return Ok(());
    };
    let command = in_background(&command).unwrap_or(command);
    let buffer = ctx.editor.tiled().0.buffer();
    ctx.editor
        .request_shell_command(ShellCommandRequest::Async { buffer, command });
    Ok(())
}

fn new_buffer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor
        .request_shell_command(ShellCommandRequest::NewBuffer);
    Ok(())
}

fn interrupt(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::ShellOutput {
        return Err(CommandError::new("Not in a shell command's output"));
    }
    let buffer = window.buffer();
    ctx.editor
        .request_shell_command(ShellCommandRequest::Interrupt { buffer });
    Ok(())
}

/// The command the prompt read, if it holds one: none for an empty one, which runs nothing.
///
/// # Errors
///
/// On Windows, where shell commands are not supported yet, and for a command past
/// [`MAX_COMMAND`].
pub(super) fn read(ctx: &Ctx<'_>) -> Result<Option<String>, CommandError> {
    if cfg!(windows) {
        return Err(CommandError::new(
            "Shell commands are not supported on Windows yet",
        ));
    }
    let command = ctx.answer().unwrap_or_default();
    if command.len() > MAX_COMMAND {
        return Err(CommandError::new("A shell command is at most 64 KiB"));
    }
    if command.trim().is_empty() {
        return Ok(None);
    }
    Ok(Some(command.to_owned()))
}

/// `command` without the `&` it ends in, and the blanks around it, if it ends in one; not one
/// that ends in `&&`, which is unfinished.
pub(crate) fn in_background(command: &str) -> Option<String> {
    let trimmed = command.trim_end_matches([' ', '\t']);
    let rest = trimmed.strip_suffix('&')?;
    if rest.ends_with('&') {
        return None;
    }
    Some(rest.trim_end_matches([' ', '\t']).to_owned())
}

#[cfg(test)]
mod tests;
