//! A terminal's OSC 8 links (ADR 0120, "OSC 52 writes and links, as amended"): `C-c RET` opens
//! the link at point in a terminal's copy, and from the live terminal enters copy mode at the
//! newest link on the screen; `terminal-copy-link` copies a link's target.
//!
//! Must not depend on: winit, the GPU, `bindings` or the host's terminals; a command asks the
//! host through `Editor::request_terminal`.
//!
//! Both are `Person`: opening starts the system's opener or a page, and a link's target is the
//! program's, which an agent reads only where the person let it read the terminal.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::TerminalRequest;

/// The link commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "terminal-open-link",
        doc: "Open the link at point in a terminal's copy; from the live terminal, enter copy mode with point on the newest link on the screen and show where it leads.\n\nA link is what a program marks with OSC 8, underlined, such as `ls --hyperlink`'s file names. A plain `https` link opens in oso's browser where it has one, else in the system's browser. An `http` link, one whose host does not read plainly, one over 2048 bytes and one of another scheme are not opened but copied to the kill ring and the clipboard, and the echo area says why. A `file:` link on this machine opens its file in the next window; one that is not there is said, never made. With Command held, the pointer over a link shows where it leads, and a click opens a link already shown.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: open_link,
        state: None,
    },
    Command {
        name: "terminal-copy-link",
        doc: "Copy where the link at point in a terminal's copy leads to the kill ring and the clipboard; from the live terminal, the newest link on the screen's.\n\nA link is what a program marks with OSC 8. While the program reads a password, the copy is secret.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy_link,
        state: None,
    },
];

/// Refuses a command outside a terminal and its copy.
fn in_terminal_or_copy(ctx: &Ctx<'_>) -> Result<(), CommandError> {
    let buffer = ctx.editor.current().1;
    if buffer.is_terminal() || buffer.mode() == Mode::TerminalCopy {
        Ok(())
    } else {
        Err(CommandError::new("Not in a terminal"))
    }
}

fn open_link(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_terminal_or_copy(ctx)?;
    ctx.editor.request_terminal(TerminalRequest::OpenLink);
    ctx.request_redraw();
    Ok(())
}

fn copy_link(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_terminal_or_copy(ctx)?;
    ctx.editor.request_terminal(TerminalRequest::CopyLink);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{Editor, TerminalRequest};

    fn run(editor: &mut Editor, name: &str) -> Result<(), String> {
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        let mut ctx = Ctx::invoked(editor, Invocation::default());
        registry
            .execute(id, &mut ctx, Args::NONE)
            .map_err(|error| error.to_string())
    }

    #[test]
    fn the_link_commands_ask_the_host_in_a_terminal_and_refuse_elsewhere() {
        let mut editor = Editor::default();
        assert!(run(&mut editor, "terminal-open-link").is_err());
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.show(terminal);
        run(&mut editor, "terminal-open-link").unwrap();
        run(&mut editor, "terminal-copy-link").unwrap();
        assert_eq!(
            editor.take_terminal_requests(),
            [TerminalRequest::OpenLink, TerminalRequest::CopyLink]
        );
    }
}
