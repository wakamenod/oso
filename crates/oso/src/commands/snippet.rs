//! Going between the stops of a snippet that a completion put in (ADR 0379): to the next, to the
//! one before, and ending it. Their keys are a layer above the buffer's while stops are left
//! (`bindings::snippet`). And making one of the person's own (ADR 0383).
//!
//! Must not depend on: winit, the GPU or the host's servers; the editor keeps the snippet.
//!
//! The stops are the person's to fill in, which an agent never sees, and their own snippets are kept
//! where no agent saves, so each is `Person`.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::ServerRequest;

/// The snippet's commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "snippet-next",
        doc: "Go to the next place to fill in of what a completion put in, its text selected so that typing replaces it.\n\nAfter the last one, go to where it ends.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: next,
        state: None,
    },
    Command {
        name: "snippet-previous",
        doc: "Go to the place to fill in before this one, its text selected so that typing replaces it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: previous,
        state: None,
    },
    Command {
        name: "snippet-quit",
        doc: "Stop filling in what a completion put in, and leave its text and the cursor as they are.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: quit,
        state: None,
    },
    Command {
        name: "new-snippet",
        doc: "Make a snippet of your own for the language of this buffer.\n\nReads the word that is typed for it and opens its file, with the selected text in it, if there is any. Nothing is written before you save. A word that a secret was yanked into is refused.",
        args: ArgSpec::Text {
            prompt: "Word for a new snippet: ",
            history: "new-snippet",
        },
        reach: Reach::Person,
        run: new,
        state: None,
    },
];

/// The host knows where the person's snippets are, and opens the file.
fn new(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(
        ctx,
        "A word holding what may be secret does not name a file",
    )?;
    let word = ctx.answer().unwrap_or_default().trim().into();
    ctx.editor.request_server(ServerRequest::NewSnippet(word));
    ctx.request_redraw();
    Ok(())
}

/// Says so if no snippet was there to act on.
fn acted(ctx: &mut Ctx<'_>, acted: bool) -> Result<(), CommandError> {
    ctx.request_redraw();
    if acted {
        Ok(())
    } else {
        Err(CommandError::new("Nothing to fill in here"))
    }
}

fn next(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let went = ctx.editor.snippet_next();
    acted(ctx, went)
}

fn previous(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let went = ctx.editor.snippet_previous();
    acted(ctx, went)
}

fn quit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let ended = ctx.editor.snippet_quit();
    acted(ctx, ended)
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
    use oso_core::editor::ServerRequest;

    use super::super::tests::editor;

    #[test]
    fn new_snippet_takes_a_word_but_not_a_secret_one() {
        let mut editor = editor("text");
        let registry = crate::commands::registry();
        let id = registry.lookup("new-snippet").unwrap();
        let mut typed = |answer: &str, secret: bool| {
            let invocation = Invocation {
                answer: Some(answer),
                answer_secret: secret,
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let result = registry.execute(id, &mut ctx, Args::NONE);
            let result = result.map_err(|e| match e {
                ExecuteError::Failed { error, .. } => error.message().to_owned(),
                other => panic!("{other}"),
            });
            (result, editor.take_server_requests())
        };
        let asked = vec![ServerRequest::NewSnippet("tfn".into())];
        assert_eq!(typed(" tfn ", false), (Ok(()), asked));
        let (refused, asked) = typed("token", true);
        assert!(refused.unwrap_err().contains("may be secret"));
        assert_eq!(asked, []);
    }
}
