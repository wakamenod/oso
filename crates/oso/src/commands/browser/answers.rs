//! The commands that answer what a page asked (ADR 0206, "Browsing", B4e): the host opens their
//! prompts when the page that asks is selected and has the keyboard, and the answer goes to the
//! page. Run by themselves, they answer nothing. Each is `Person`: a page's question is the
//! person's to answer, never an agent's.
//!
//! Must not depend on: CEF or the host's pages; a command asks the host through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::BrowserRequest;

/// The command a page's text question, or an authentication's user name, runs with the answer.
pub const ANSWER: &str = "browser-page-answer";
/// The command `y` to a page's `confirm` runs.
pub const CONFIRMED: &str = "browser-page-confirmed";
/// The command an authentication's password runs with it.
pub const PASSWORD: &str = "browser-page-password";
/// The command a page's file chooser runs with each path.
pub const FILE: &str = "browser-page-file";

/// The answers' commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: ANSWER,
        doc: "Answer what the selected web page asked: dismiss its alert, give its prompt a text, or give a site a user name.\n\nThe host opens this prompt when the page asks and is selected; run by itself, it answers nothing.",
        args: ArgSpec::Text {
            prompt: "Answer: ",
            history: "",
        },
        reach: Reach::Person,
        run: answer,
        state: None,
    },
    Command {
        name: CONFIRMED,
        doc: "Say yes to the selected web page's confirm, as `y` to its question does; `n` and C-g say no.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: confirmed,
        state: None,
    },
    Command {
        name: PASSWORD,
        doc: "Give a site's authentication the password it asked for, read as a passphrase.\n\nThe host opens this prompt after the user name; run by itself, it answers nothing.",
        args: ArgSpec::Passphrase {
            prompt: "Password: ",
        },
        reach: Reach::Person,
        run: password,
        state: None,
    },
    Command {
        name: FILE,
        doc: "Give the selected web page's file chooser a file to upload; an empty answer ends a chooser of several.\n\nA file whose name may hold secrets is refused. The host opens this prompt; run by itself, it answers nothing.",
        args: ArgSpec::Text {
            prompt: "File: ",
            history: "",
        },
        reach: Reach::Person,
        run: file,
        state: None,
    },
];

/// Asks the host to give what was read, refusing an answer a secret was yanked into, as it
/// would go to a site.
fn give(ctx: &mut Ctx<'_>, ok: bool) -> Result<(), CommandError> {
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "An answer holding what may be secret is not given to a page",
        ));
    }
    let text = ctx.answer().map(str::to_owned);
    ctx.editor
        .request_browser(BrowserRequest::PageAnswer { ok, text });
    ctx.request_redraw();
    Ok(())
}

fn answer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    give(ctx, true)
}

fn confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    give(ctx, ctx.confirmed())
}

fn password(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // A passphrase's prompt may hold secrets by nature: it goes to the site that asked.
    let text = ctx.answer().map(str::to_owned);
    ctx.editor
        .request_browser(BrowserRequest::PageAnswer { ok: true, text });
    ctx.request_redraw();
    Ok(())
}

fn file(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    give(ctx, true)
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
    use oso_core::editor::BrowserRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn an_answer_goes_to_the_host_and_a_yanked_secret_does_not() {
        let mut editor = editor("text");
        // Run by itself, `y`'s command was not confirmed: it says no.
        let (result, _) = run(&mut editor, super::CONFIRMED, Args::NONE);
        assert_eq!(result, Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::PageAnswer {
                ok: false,
                text: None
            }]
        );
        let registry = crate::commands::registry();
        let id = registry.lookup(super::ANSWER).unwrap();
        let mut answered = |secret: bool| {
            let invocation = Invocation {
                answer: Some("hello"),
                answer_secret: secret,
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            registry
                .execute(id, &mut ctx, Args::NONE)
                .map_err(|e| match e {
                    ExecuteError::Failed { error, .. } => error.message().to_owned(),
                    other => panic!("{other}"),
                })
        };
        assert!(answered(true).is_err());
        assert_eq!(answered(false), Ok(()));
        assert_eq!(
            editor.take_browser_requests(),
            [BrowserRequest::PageAnswer {
                ok: true,
                text: Some("hello".into())
            }]
        );
    }

    #[test]
    fn a_password_and_a_file_go_to_the_host() {
        let mut editor = editor("text");
        let registry = crate::commands::registry();
        for (name, secret, given) in [
            (super::PASSWORD, true, true),
            (super::FILE, false, true),
            (super::FILE, true, false),
        ] {
            let id = registry.lookup(name).unwrap();
            let invocation = Invocation {
                answer: Some("/tmp/x"),
                answer_secret: secret,
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let ran = registry.execute(id, &mut ctx, Args::NONE).is_ok();
            assert_eq!(ran, given, "{name}");
            let asked = editor.take_browser_requests();
            let expected = given.then(|| BrowserRequest::PageAnswer {
                ok: true,
                text: Some("/tmp/x".into()),
            });
            assert_eq!(asked, expected.into_iter().collect::<Vec<_>>(), "{name}");
        }
    }
}
