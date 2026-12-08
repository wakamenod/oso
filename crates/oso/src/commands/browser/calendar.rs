//! The calendar (ADR 0253, "The calendar"): `browser-calendar` (`C-c w c`) shows the calendar's
//! page in a float, at the floating terminal's size, and hides it again. The command only asks:
//! the host keeps the page and its view.
//!
//! Must not depend on: CEF, files or `bindings`; a command asks the host through the editor.
//!
//! `Person`: the page holds the person's schedule, which no agent reads.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

/// The calendar's command.
pub const COMMANDS: &[Command] = &[Command {
    name: "browser-calendar",
    doc: "Show the calendar in a float over the frame, or hide it while it shows.\n\nThe calendar is one web page, at the address [browser] calendar gives in config.toml, Google Calendar unless it says. It is no space's: it is in no list of pages and never saved, and it stays open while hidden, so that it shows at once. You sign in to it in the page, once; its cookies stay in oso's own browser profile. Its keys are a page's; C-g or C-c w c hides it, and any other of oso's keys hides it and acts beneath. Agents never see it. C-c w c.",
    args: ArgSpec::None,
    reach: Reach::Person,
    run: calendar,
    state: None,
}];

fn calendar(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_browser(BrowserRequest::Calendar);
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::Args;
    use oso_core::editor::BrowserRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn the_calendar_is_asked_for() {
        let mut editor = editor("text");
        assert_eq!(run(&mut editor, "browser-calendar", Args::NONE).0, Ok(()));
        assert_eq!(editor.take_browser_requests(), [BrowserRequest::Calendar]);
    }
}
