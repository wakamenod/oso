//! A native session's plan, as commands (ADR 0165, part 3d; ADR 0353): on its request's line it is
//! approved with accept edits (`a`) or auto (`A`, after `y` to a question) after it, or edited (`e`)
//! in `*plan: NAME*`, where `C-c C-c` approves the edit, `C-c C-a` and `C-c C-A` with those modes,
//! after `y` to a question if it differs, and `C-c C-k` gives it up. The line's other keys are a
//! call's (`request`). Each asks the host, which holds the call and answers its bridge; a note is read
//! in the minibuffer, from the host, which opens [`REQUEST_NOTE`]'s prompt.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host for the rest.
//!
//! Every key is `Person`: what these answer lets a call of a session run, which no agent may
//! do (ADR 0165, Q2).

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Approval, NativeAction, SessionRequest};

use super::native::at_point;

/// The command a question's `y` runs to approve a plan (part 3d).
pub const PLAN_CONFIRMED: &str = "native-plan-confirmed";
/// The command whose prompt reads a denial's note.
pub const REQUEST_NOTE: &str = "native-request-note-text";

/// The commands of a native session's plan.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "native-plan-approve-accept-edits",
        doc: "Approve the plan a native session's request shows, or as edited in *plan: NAME*, and let the session's edits run unasked after it (accept edits): `a` on its line, `C-c C-a` in the edit, after `y` to a question if it differs from Claude's plan.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: approve_accept_edits,
        state: None,
    },
    Command {
        name: "native-plan-approve-auto",
        doc: "Approve the plan a native session's request shows, or as edited in *plan: NAME*, and leave the session in auto mode after it, whose classifier lets what it judges safe run unasked, after `y` to a question: `A` on its line, `C-c C-A` in the edit.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: approve_auto,
        state: None,
    },
    Command {
        name: "native-plan-edit",
        doc: "Edit the plan a native session's request shows, in *plan: NAME*, in place of the session's transcript: C-c C-c there approves the edit, C-c C-k gives it up.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: edit_plan,
        state: None,
    },
    Command {
        name: "native-plan-approve",
        doc: "Approve the plan of a native session as edited in *plan: NAME*, after `y` to a question if the edit differs from Claude's plan: the session's claude is given the edit.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: plan_approve,
        state: None,
    },
    Command {
        name: "native-plan-cancel",
        doc: "Give up the edit of a native session's plan in *plan: NAME*, and go back to its line: the plan still waits.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: plan_cancel,
        state: None,
    },
    Command {
        name: PLAN_CONFIRMED,
        doc: "Answer as a native session's request's line or *plan: NAME* asked about, after `y` to its question: approve the plan, or allow the call unread.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: confirmed,
        state: None,
    },
    Command {
        name: REQUEST_NOTE,
        doc: "Give the request the host asked about the note read in its prompt, and deny its call with it.",
        args: ArgSpec::Text {
            prompt: "Deny with a note: ",
            history: "native-request-note",
        },
        reach: Reach::Person,
        run: text,
        state: None,
    },
];

fn approve_accept_edits(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Approve(Approval::AcceptEdits))
}

fn approve_auto(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Approve(Approval::Auto))
}

fn edit_plan(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::EditPlan)
}

fn plan_approve(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Approve(Approval::Manual))
}

fn plan_cancel(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    at_point(ctx, NativeAction::Cancel)
}

fn confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new("The plan's question answers this"));
    }
    at_point(ctx, NativeAction::Confirmed)
}

/// The answer of [`REQUEST_NOTE`]'s prompt, for the request the host asked about.
fn text(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    // A yank of a secret entry turns it secret: it never goes to the session.
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "The text holds secret text, which is not sent: write it again without it",
        ));
    }
    let text = match ctx.answer().map(str::trim) {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => return Err(CommandError::new("Nothing written")),
    };
    ctx.editor
        .request_session(SessionRequest::RequestText(text));
    Ok(())
}
