//! jejeje, the client of the competitive programming CLI `je` (ADR 0191). The commands only
//! ask: the host finds `je`, runs it and reads `.je-meta.json` on a thread of its own. Until
//! `je` is found, they are hidden: `M-x` leaves them out and `C-c j` is not bound.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host
//! through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::JejejeRequest;

/// The names the host hides while no `je` is found: the commands and their menu.
pub const HIDDEN: [&str; 4] = [
    "jejeje-browse-problem",
    "jejeje-template",
    "jejeje-version",
    "jejeje",
];

/// jejeje's commands. Each needs the person: it runs `je` or the system's opener.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "jejeje-browse-problem",
        doc: "Open the current problem's page in the browser.\n\nReads the `.je-meta.json` that `je prepare` wrote, in this buffer's directory or the nearest one above, and opens the page of the task named as the directory is, told apart from case, else the contest's page. Only a page of AtCoder, Codeforces, yukicoder or AOJ opens, by `https`; any other address the file gives is shown in the echo area and put in the kill ring, for `C-y`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: browse_problem,
        state: None,
    },
    Command {
        name: "jejeje-template",
        doc: "Open je's template directory: the file named as this buffer's, else its listing.\n\nAsks `je config template_dir` where the templates are. A directory that is not there yet is made first, and the echo area says so.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: template,
        state: None,
    },
    Command {
        name: "jejeje-version",
        doc: "Show the version of je in the echo area.\n\nRuns `je -V`: `[jejeje] je` names it by absolute path, else it is found on `PATH`, leaving out the current directory and the project. oso never downloads or updates je.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: version,
        state: None,
    },
];

/// Asks the host for what `request` makes of the selected window's buffer.
fn ask(ctx: &mut Ctx<'_>, request: fn(oso_core::buffer::BufferId) -> JejejeRequest) {
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_jejeje(request(buffer));
    ctx.request_redraw();
}

fn browse_problem(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::BrowseProblem { buffer });
    Ok(())
}

fn template(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::Template { buffer });
    Ok(())
}

fn version(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::Version { buffer });
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::Args;
    use oso_core::editor::JejejeRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn the_commands_ask_the_host_for_the_selected_buffer() {
        let mut editor = editor("text");
        let buffer = editor.window().buffer();
        for name in ["jejeje-browse-problem", "jejeje-template", "jejeje-version"] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
        }
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::BrowseProblem { buffer },
                JejejeRequest::Template { buffer },
                JejejeRequest::Version { buffer },
            ]
        );
    }

    #[test]
    fn every_command_is_hidden_with_its_menu() {
        let registry = crate::commands::registry();
        for name in super::HIDDEN {
            let known = registry.lookup(name).is_some() || name == "jejeje";
            assert!(known, "{name}");
        }
        for command in super::COMMANDS {
            assert!(super::HIDDEN.contains(&command.name), "{}", command.name);
        }
    }
}
