//! A native session's side questions (ADR 0239): `side-question` opens `*btw: NAME*` in a float,
//! or with none asked yet reads one, and the float's keys ask another, cancel, copy and forget.
//! The commands only ask: the host knows which session a buffer is of, writes the question to
//! its CLI and draws the answer.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host
//! through the editor.
//!
//! Every command is `Person`: a side question spends the person's plan on a model call, and the
//! question and its answers are the person's, withheld from agents as the float's buffer is.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{NativeAction, SessionRequest};

/// The command whose prompt reads a side question for the session the host chose.
pub const SIDE_QUESTION_TEXT: &str = "side-question-text";

/// The command whose prompt reads which running native session `side-question` is for, from a
/// buffer of none.
pub const SIDE_QUESTION_SESSION: &str = "side-question-session";

/// The list [`SIDE_QUESTION_SESSION`] completes over: the running native sessions, the one
/// shown last first, which the host gives before it opens the prompt.
pub const SIDE_SESSIONS_LIST: &str = "side-sessions";

/// The side questions' commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "side-question",
        doc: "Show the side questions asked of the selected native session, and their answers, in a float; with none asked yet, read one and ask it.

From a buffer that is no native session's, it first reads which running native session, the one shown last first.

A side question goes to the session's Claude beside the conversation: the model sees the conversation so far but runs no tool, and neither the question nor the answer joins the conversation or its transcript. `/btw QUESTION` in the composer asks one too, even while a turn runs. Answers come whole, not streamed; one question is answered at a time, and one not answered in 120 s is given up. Each new question is sent with the last ten answered, so it can follow on from them.

In the float, `a` asks another, `k` cancels the one being answered, `w` copies the last answer's Markdown and `x` forgets them all. They are kept in memory only, until the session closes or oso restarts.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: show,
        state: None,
    },
    Command {
        name: SIDE_QUESTION_TEXT,
        doc: "Ask the native session the host chose the side question read in its prompt.\n\n`side-question` and `a` in `*btw: NAME*` open this prompt.",
        args: ArgSpec::Text {
            prompt: "Side question: ",
            history: "side-question",
        },
        reach: Reach::Person,
        run: text,
        state: None,
    },
    Command {
        name: SIDE_QUESTION_SESSION,
        doc: "Show the side questions of the running native session read in its prompt, or with none asked yet, read one.\n\n`side-question` opens this prompt from a buffer that is no native session's, its sessions the one shown last first.",
        args: ArgSpec::Listed {
            list: SIDE_SESSIONS_LIST,
            prompt: "Side question in session:",
            history: "side-question-session",
        },
        reach: Reach::Person,
        run: session,
        state: None,
    },
    Command {
        name: "side-question-ask",
        doc: "Read another side question for the session `*btw: NAME*` shows, and ask it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: ask,
        state: None,
    },
    Command {
        name: "side-question-cancel",
        doc: "Cancel the side question being answered in the session `*btw: NAME*` shows.\n\nThe CLI is told to stop, and an answer that comes later is dropped.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: cancel,
        state: None,
    },
    Command {
        name: "side-question-copy",
        doc: "Copy the last answer `*btw: NAME*` shows, as the model wrote its Markdown, to the kill ring and the clipboard.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: copy,
        state: None,
    },
    Command {
        name: "side-question-clear",
        doc: "Forget the side questions of the session `*btw: NAME*` shows, and their answers, so that the next one is asked with none of them.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: clear,
        state: None,
    },
];

fn show(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor
        .request_session(SessionRequest::SideQuestion(None));
    ctx.request_redraw();
    Ok(())
}

/// The answer of [`SIDE_QUESTION_TEXT`]'s prompt, for the session the host read it for.
fn text(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    // A yank of a secret entry turns it secret: it never goes to the session.
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "The question holds secret text, which is not sent: write it again without it",
        ));
    }
    let question = match ctx.answer().map(str::trim) {
        Some(question) if !question.is_empty() => question.to_owned(),
        _ => return Err(CommandError::new("No question")),
    };
    ctx.editor
        .request_session(SessionRequest::SideQuestion(Some(question)));
    ctx.request_redraw();
    Ok(())
}

/// The answer of [`SIDE_QUESTION_SESSION`]'s prompt.
fn session(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let name = match ctx.answer() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => return Err(CommandError::new("No session")),
    };
    ctx.editor
        .request_session(SessionRequest::SideQuestionSession(name));
    ctx.request_redraw();
    Ok(())
}

fn ask(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_float(ctx, NativeAction::SideQuestionAsk)
}

fn cancel(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_float(ctx, NativeAction::SideQuestionCancel)
}

fn copy(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_float(ctx, NativeAction::SideQuestionCopy)
}

fn clear(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_float(ctx, NativeAction::SideQuestionClear)
}

/// Asks the host for `action` on the session whose side questions the selected buffer is.
fn in_float(ctx: &mut Ctx<'_>, action: NativeAction) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::SideQuestion {
        return Err(CommandError::new("This buffer holds no side questions"));
    }
    let buffer = window.buffer();
    ctx.editor.request_session(SessionRequest::Native {
        buffer,
        line: 0,
        action,
    });
    ctx.request_redraw();
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{NativeAction, SessionRequest};

    use crate::commands::tests::{editor, run};

    #[test]
    fn side_question_asks_the_host_and_the_float_s_keys_need_its_buffer() {
        let mut editor = editor("text");
        assert_eq!(run(&mut editor, "side-question", Args::NONE).0, Ok(()));
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::SideQuestion(None)]
        );
        for name in [
            "side-question-ask",
            "side-question-cancel",
            "side-question-copy",
            "side-question-clear",
        ] {
            assert!(run(&mut editor, name, Args::NONE).0.is_err(), "{name}");
        }
        assert_eq!(editor.take_session_requests(), []);
        // The picker's answer names the session, as the host listed it.
        let registry = crate::commands::registry();
        let id = registry.lookup("side-question-session").unwrap();
        let invocation = Invocation {
            answer: Some("proj"),
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(&mut editor, invocation);
        registry.execute(id, &mut ctx, Args::NONE).unwrap();
        assert_eq!(
            editor.take_session_requests(),
            [SessionRequest::SideQuestionSession("proj".to_owned())]
        );

        let id = editor.add_internal_buffer("*btw: a*", Mode::SideQuestion);
        editor.show(id);
        let keys = [
            ("side-question-ask", NativeAction::SideQuestionAsk),
            ("side-question-cancel", NativeAction::SideQuestionCancel),
            ("side-question-copy", NativeAction::SideQuestionCopy),
            ("side-question-clear", NativeAction::SideQuestionClear),
        ];
        for (name, action) in keys {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
            assert_eq!(
                editor.take_session_requests(),
                [SessionRequest::Native {
                    buffer: id,
                    line: 0,
                    action
                }]
            );
        }
    }
}
