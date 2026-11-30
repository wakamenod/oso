//! The browser's commands (ADR 0206), in builds with the `browser` feature: for now, looking
//! for a new CEF build. The command only asks: the host's updater fetches and verifies off the
//! UI thread, and says what it found in `*Messages*`.
//!
//! Must not depend on: processes, files or `bindings`; a command asks the host through the
//! editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};

/// The browser's commands.
pub const COMMANDS: &[Command] = &[Command {
    name: "browser-update-check",
    doc: "Look for a new build of CEF, the browser's engine, now.\n\nFetches the list of builds from oso's repository with /usr/bin/curl and, if a newer build serves this oso, fetches it from Spotify's host, checks its size and SHA-256 against the list, and keeps it under the state directory's browser/cef/, waiting to be installed. *Messages* says what it found, also when there is nothing new. oso also looks about once a day unless [browser] update is \"off\" in config.toml.",
    args: ArgSpec::None,
    // It starts curl and tar.
    reach: Reach::Person,
    run: update_check,
    state: None,
}];

fn update_check(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.request_browser_update_check();
    ctx.editor.echo("Looking for a new CEF build…");
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::commands::tests::{editor, run};
    use oso_core::command::Args;

    #[test]
    fn the_check_is_asked_of_the_host() {
        let mut editor = editor("text");
        let (result, _) = run(&mut editor, "browser-update-check", Args::NONE);
        assert_eq!(result, Ok(()));
        assert!(editor.take_browser_update_check());
    }
}
