//! enghi, the client of the person's local wiki and GTD server (ADR 0191). The commands only
//! ask: the host calls enghi through curl and opens its pages on a thread of its own. Until
//! `[enghi] url` is set, they are hidden: `M-x` leaves them out and nothing of enghi runs.
//!
//! Must not depend on: processes or `bindings`; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::EnghiRequest;

/// The names the host hides while `[enghi] url` is not set. enghi has no menu.
pub const HIDDEN: [&str; 3] = ["enghi-browse-gtd", "enghi-capture", "enghi-status"];

/// The most characters a capture takes: a line, never a pasted document.
pub const MAX_CAPTURE: usize = 1000;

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
    Command {
        name: "enghi-capture",
        doc: "Capture a line to enghi's Inbox, then have Claude tidy it in the background.\n\nThe line goes to enghi at once, through curl; capturing never waits for Claude. Then, unless `[enghi] tidy = false`, `claude -p` with `[enghi] tidy_model` (`haiku` unless set) is given the line alone, and turns it into a short title and a note, the line as typed kept at the note's end. The change carries the version the capture returned, so an item changed meanwhile is left alone. A line typed while a buffer that may hold secrets is shown is captured but not tidied, and one holding what was yanked from such a buffer is not sent.",
        args: ArgSpec::Text {
            prompt: "Capture: ",
            history: "enghi-capture",
        },
        reach: Reach::Person,
        run: capture,
        state: None,
    },
];

fn status(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_enghi(EnghiRequest::Status);
    ctx.request_redraw();
    Ok(())
}

fn capture(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let text = ctx.answer().unwrap_or("").trim();
    if text.is_empty() {
        return Err(CommandError::new("Nothing to capture"));
    }
    // Neither enghi nor Claude gets what was yanked from a buffer that may hold secrets
    // (ADR 0191).
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "A capture holding what may be secret is not sent",
        ));
    }
    if text.chars().count() > MAX_CAPTURE {
        return Err(CommandError::new(format!(
            "A capture takes at most {MAX_CAPTURE} characters"
        )));
    }
    let request = EnghiRequest::Capture {
        text: text.to_owned(),
        // What was typed beside a buffer that may hold secrets may have been read off it.
        tidy: !ctx.answer_around_secret(),
    };
    ctx.editor.request_enghi(request);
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

    /// Runs `enghi-capture` with `answer`, yanked from a secret if `secret`, typed around one
    /// shown if `around`; what it said if it failed, and what it asked.
    fn capture(
        answer: &str,
        secret: bool,
        around: bool,
    ) -> (Result<(), String>, Vec<EnghiRequest>) {
        use oso_core::command::{Ctx, ExecuteError, Invocation};
        let mut editor = editor("text");
        let registry = crate::commands::registry();
        let id = registry.lookup("enghi-capture").unwrap();
        let invocation = Invocation {
            answer: Some(answer),
            answer_secret: secret,
            answer_around_secret: around,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(&mut editor, invocation);
        let result = (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        });
        (result, editor.take_enghi_requests())
    }

    #[test]
    fn a_capture_asks_for_its_trimmed_line_tidied_unless_around_a_secret() {
        let tidied = EnghiRequest::Capture {
            text: "buy milk".into(),
            tidy: true,
        };
        assert_eq!(
            capture("  buy milk \n", false, false),
            (Ok(()), vec![tidied])
        );
        let untidied = EnghiRequest::Capture {
            text: "buy milk".into(),
            tidy: false,
        };
        assert_eq!(capture("buy milk", false, true), (Ok(()), vec![untidied]));
    }

    #[test]
    fn an_empty_long_or_secret_capture_is_refused_and_asks_nothing() {
        let (said, asked) = capture(" \t ", false, false);
        assert_eq!(said, Err("Nothing to capture".to_owned()));
        assert!(asked.is_empty());
        let (said, asked) = capture("token", true, false);
        assert_eq!(
            said,
            Err("A capture holding what may be secret is not sent".to_owned())
        );
        assert!(asked.is_empty());
        let long = "a".repeat(super::MAX_CAPTURE + 1);
        let (said, asked) = capture(&long, false, false);
        assert!(said.is_err(), "{said:?}");
        assert!(asked.is_empty());
        let most = "a".repeat(super::MAX_CAPTURE);
        assert_eq!(capture(&most, false, false).0, Ok(()));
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
