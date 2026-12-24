//! A native session's request's line, as keys (ADR 0182): `y` allows the call once all of it was
//! read, `C-u y` asks to allow it unread, `n` and `C-c C-k` deny it, `N` with a note, `RET` shows
//! its input, `SPC`, `DEL`, `C-v` and `M-v` page the transcript and `M-<` and `M->` go to its block's
//! ends, and `C-c C-o` and `C-g` leave it for the transcript. `C-c C-j`, in the transcript and the
//! composer, goes to the request, and opens a call's questions' float. In the float (ADR 0310):
//! `C-n` and `C-p` move the mark, `M-n` and `M-p` jump between questions, `RET` and `SPC` take or
//! toggle the option it is on, write `Other`'s words or send, a digit picks the option it numbers,
//! `C-c C-c` sends every answer, `C-c C-k` declines, and `q` and `C-g` hide it.
//! Each asks the host, which holds the call and answers its bridge.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host for the rest.
//!
//! Every key is `Person`: what a line answers lets a call of a session run, which no agent may do,
//! and what it shows is what the person read of it.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{NativeAction, SessionRequest};

use super::native::at_point;

/// The command whose prompt reads a question's own words, which the host opens as `RET` takes the
/// `Other` row of a questions' float (ADR 0310).
pub const OWN_TEXT: &str = "native-request-own-text";

/// The commands of a native session's request's line, and of its questions' float.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "native-request-allow",
        doc: "Allow the call a native session's request asks about, once, or approve its plan, if all of it was read.\n\nElse show what was not. With a prefix argument, allow or approve it unread, after `y` to a question that says what was not read.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: allow,
        state: None,
    },
    Command {
        name: "native-request-deny",
        doc: "Deny the call a native session's request asks about, or decline its plan, to keep planning.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: deny,
        state: None,
    },
    Command {
        name: "native-request-note",
        doc: "Deny the call or the plan a native session's request asks about with a note, read in the minibuffer, which the session's claude is told.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: note,
        state: None,
    },
    Command {
        name: "native-request-input",
        doc: "Show the whole input of the call a native session's request asks about, read-only, as JSON in `*result: NAME*`; a plan as Claude wrote it, in its place, and again as a reply is drawn.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: input,
        state: None,
    },
    Command {
        name: "native-request-read-on",
        doc: "Show the next page of the transcript above a native session's request's line, times the count; at its end, what of the request was not read.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: read_on,
        state: None,
    },
    Command {
        name: "native-request-read-back",
        doc: "Show the page before of the transcript above a native session's request's line, times the count.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: read_back,
        state: None,
    },
    Command {
        name: "native-request-first",
        doc: "Show the start of a native session's request in its transcript.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: first,
        state: None,
    },
    Command {
        name: "native-request-last",
        doc: "Show the end of a native session's request in its transcript.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: last,
        state: None,
    },
    Command {
        name: "native-request-leave",
        doc: "Leave a native session's request's line for its transcript: the request waits on.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: leave,
        state: None,
    },
    Command {
        name: "native-request-next-choice",
        doc: "Move the mark of a native session's questions' float to the next row, times the count: across every option and `Other` row of every question, to `Send`.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: next_choice,
        state: None,
    },
    Command {
        name: "native-request-previous-choice",
        doc: "Move the mark of a native session's questions' float to the row before, times the count.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: previous_choice,
        state: None,
    },
    Command {
        name: "native-request-next-question",
        doc: "Move the mark of a native session's questions' float to the first option of the next question, times the count.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: next_question,
        state: None,
    },
    Command {
        name: "native-request-previous-question",
        doc: "Move the mark of a native session's questions' float to the first option of the question before, times the count; from `Send`, to the last question.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: previous_question,
        state: None,
    },
    Command {
        name: "native-request-take",
        doc: "Take the option the mark of a native session's questions' float is on; in a question that takes several, mark or unmark it. On `Other`, write your own words in a prompt; on `Send`, send every answer.\n\nIn a call of one question that takes one option, taking it sends it, once it was read and the quiet wait passed.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: take,
        state: None,
    },
    Command {
        name: "native-request-pick",
        doc: "Take the option the digit typed numbers of the question at the mark of a native session's questions' float, as `RET` on it would.\n\nIt picks nothing in the float's first half second, nor from a macro.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: pick,
        state: None,
    },
    Command {
        name: "native-request-answer",
        doc: "Send every answer of a native session's questions' float in the call's one reply, once each question has one and was read, and the quiet wait passed since the float showed and the picks last changed.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: answer,
        state: None,
    },
    Command {
        name: "native-request-decline",
        doc: "Decline to answer a native session's questions.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: decline,
        state: None,
    },
    Command {
        name: OWN_TEXT,
        doc: "Give a question of a native session's questions' float the words read in the prompt `RET` on its `Other` row opened: they stand in for its picks, and blank ones take them away.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: own_text,
        state: None,
    },
    Command {
        name: "native-session-request",
        doc: "Go to what waits for the person of the native session whose transcript or composer this is: its request's line, or its questions' float, which opens.\n\nWith none, go to an agent's question that waits for you, as `request-go` does.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: request,
        state: None,
    },
];

fn allow(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let action = match args.raw() {
        Some(_) => NativeAction::Unread,
        None => NativeAction::Allow,
    };
    at_point(ctx, action)
}

fn deny(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Deny)
}

fn note(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Note)
}

fn input(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Open)
}

fn read_on(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::ReadOn(pages(args.count())))
}

fn read_back(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(
        ctx,
        NativeAction::ReadOn(pages(args.count().saturating_neg())),
    )
}

/// `count` pages, the ends' values aside.
fn pages(count: isize) -> isize {
    count.clamp(isize::MIN + 1, isize::MAX - 1)
}

fn first(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::ReadOn(isize::MIN))
}

fn last(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::ReadOn(isize::MAX))
}

fn leave(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Transcript)
}

fn request(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Request)
}

fn next_choice(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Choice(args.count()))
}

fn previous_choice(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Choice(args.count().saturating_neg()))
}

fn next_question(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Question(args.count()))
}

fn previous_question(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Question(args.count().saturating_neg()))
}

fn take(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Take)
}

/// A digit in a questions' float: it picks the option it numbers (ADR 0310).
fn pick(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let number = (ctx.key_char()).and_then(|typed| typed.to_digit(10));
    match number.and_then(|n| usize::try_from(n).ok()) {
        Some(number) if number > 0 => at_point(ctx, NativeAction::Pick(number)),
        _ => Err(CommandError::new("A digit from 1 to 9 picks an option")),
    }
}

fn answer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Send)
}

fn decline(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Deny)
}

/// The answer of [`OWN_TEXT`]'s prompt, for the question the host asked about.
fn own_text(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    // A yank of a secret entry turns it secret: it never goes to the session.
    super::super::refuse_secret_answer(
        ctx,
        "The answer holds secret text, which is not sent: write it again without it",
    )?;
    let Some(text) = ctx.answer() else {
        return Err(CommandError::new("No question asked for your words"));
    };
    let text = text.to_owned();
    ctx.editor.request_session(SessionRequest::CardText(text));
    Ok(())
}
