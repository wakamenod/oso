//! A native session's request's line, as keys (ADR 0182): `y` allows the call once all of it was
//! read, `C-u y` asks to allow it unread, `n` and `C-c C-k` deny it, `N` with a note, `RET` shows
//! its input, `SPC`, `DEL`, `C-v` and `M-v` page the transcript and `M-<` and `M->` go to its block's
//! ends, and `C-c C-o` and `C-g` leave it for the transcript. `C-c C-j`, in the transcript and the
//! composer, goes to the request. A question's answer input: `C-n` and `C-p` move the mark, `RET`
//! takes the option it is on or gives those `TAB` marked, `C-c C-c` gives the person's own words,
//! `C-g` clears them, `C-c C-k` declines, and `M-p` and `M-n` walk the own answers given before; a
//! digit, with nothing typed there, takes the option it numbers (ADR 0315).
//! Each asks the host, which holds the call and answers its bridge.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host for the rest.
//!
//! Every key is `Person`: what a line answers lets a call of a session run, which no agent may do,
//! and what it shows is what the person read of it.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::NativeAction;

use super::native::at_point;

/// The commands of a native session's request's line.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "native-request-allow",
        doc: "Allow the call a native session's request asks about, once, if all of it was read.\n\nElse show what was not. With a prefix argument, allow it unread, after `y` to a question that says what was not read.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: allow,
        state: None,
    },
    Command {
        name: "native-request-deny",
        doc: "Deny the call a native session's request asks about.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: deny,
        state: None,
    },
    Command {
        name: "native-request-note",
        doc: "Deny the call a native session's request asks about with a note, read in the minibuffer, which the session's claude is told.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: note,
        state: None,
    },
    Command {
        name: "native-request-input",
        doc: "Show the whole input of the call a native session's request asks about, read-only, as JSON in `*result: NAME*`.",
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
        doc: "Move the mark of a native session's question to its next option, times the count; past the last, to the answer input. In an answer of several lines, a line down.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: next_choice,
        state: None,
    },
    Command {
        name: "native-request-previous-choice",
        doc: "Move the mark of a native session's question to its option before, times the count; from the answer input, to the last option. In an answer of several lines, a line up, and from its first line to the options.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: previous_choice,
        state: None,
    },
    Command {
        name: "native-request-take",
        doc: "Answer a native session's question with the option the mark is on, once the question and that option were read; in a question that takes several, with those marked. On the answer input, a line break.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: take,
        state: None,
    },
    Command {
        name: "native-request-pick",
        doc: "Take the option of a native session's question that the digit typed numbers, as the mark on it and `RET` would, once the question and that option were read; in a question that takes several, mark or unmark it, as `TAB` would.\n\nWith text in the answer input, the digit is text.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: pick,
        state: None,
    },
    Command {
        name: "native-request-mark",
        doc: "Mark the option the mark is on of a native session's question that takes several, or unmark it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: mark,
        state: None,
    },
    Command {
        name: "native-request-answer",
        doc: "Answer a native session's question in your own words, the answer input's text, once the question was read. Options marked are not given.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: answer,
        state: None,
    },
    Command {
        name: "native-request-answer-clear",
        doc: "Clear a native session's question's answer input, its text kept in the history of own answers; empty, go to the transcript: the question waits on.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: answer_clear,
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
        name: "native-request-previous-answer",
        doc: "Put the own answer given before, times the count, in a native session's question's answer input, from the session's history of own answers, kept in memory only.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: previous_answer,
        state: None,
    },
    Command {
        name: "native-request-next-answer",
        doc: "Put the own answer given after the one shown, times the count, in a native session's question's answer input.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: next_answer,
        state: None,
    },
    Command {
        name: "native-session-request",
        doc: "Go to what waits for the person of the native session whose transcript or composer this is: its request's line, or its card.\n\nWith none, go to an agent's question that waits for you, as `request-go` does.",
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

fn take(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Take)
}

/// A digit in a question's answer input: with nothing typed there, it picks that option (ADR 0315);
/// else it is text, as any other.
fn pick(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let number = (ctx.key_char()).and_then(|typed| typed.to_digit(10));
    let empty = ctx.editor.current().1.text().is_empty();
    match number.and_then(|n| usize::try_from(n).ok()) {
        Some(number) if empty && number > 0 => at_point(ctx, NativeAction::Pick(number)),
        _ => super::super::edit::self_insert_command(ctx, args),
    }
}

fn mark(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Mark)
}

fn answer(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Send)
}

fn answer_clear(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Cancel)
}

fn decline(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Deny)
}

fn previous_answer(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::History(args.count()))
}

fn next_answer(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::History(args.count().saturating_neg()))
}
