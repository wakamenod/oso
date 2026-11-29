//! enghi, the client of the person's local wiki and GTD server (ADR 0191). The commands only
//! ask: the host calls enghi through curl and opens its pages on a thread of its own. Until
//! `[enghi] url` is set, they are hidden: `M-x` leaves them out and nothing of enghi runs.
//!
//! Must not depend on: processes or `bindings`; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::EnghiRequest;

/// The names the host hides while `[enghi] url` is not set. enghi has no menu.
pub const HIDDEN: [&str; 2] = ["enghi-browse-gtd", "enghi-status"];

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
