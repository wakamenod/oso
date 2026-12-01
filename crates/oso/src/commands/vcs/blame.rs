//! Source control's commands for a file's annotation (ADR 0209), as Emacs's `vc-annotate`:
//! annotating the file of the current buffer (`C-x v g`), and the keys of an annotation:
//! going to a line of the file, showing or hiding the columns, and reading it again.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command asks the host, which reads the
//! annotation on a thread of its own. Every command here that makes the host run git is
//! `Person` (ADR 0085).

use oso_core::buffer::{BufferId, Mode};
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{BlameAct, BlameTarget, GitRequest};

/// Why a restricted project gets no annotation.
pub(crate) const RESTRICTED: &str =
    "An annotation runs git, which this project is not trusted to run: M-x trust-project";

/// The keys of an annotation and their commands, which `bindings` binds in its keymap, as
/// Emacs's `vc-annotate-mode` has them.
pub const KEYS: &[(&str, &str)] = &[
    ("RET", "git-annotate-visit"),
    ("v", "git-annotate-toggle-columns"),
    ("g", "git-annotate-refresh"),
    ("q", "quit-window"),
];

macro_rules! command {
    ($name:literal, $doc:literal, $args:expr, $reach:expr, $run:ident) => {
        Command {
            name: $name,
            doc: $doc,
            args: $args,
            reach: $reach,
            run: $run,
            state: None,
        }
    };
}

/// The commands of an annotation.
pub const COMMANDS: &[Command] = &[
    command!(
        "git-annotate",
        "Annotate the current buffer's file: each line with the commit that last changed it, coloured by its age, in `*annotate: NAME*` (`C-x v g`), as Emacs's `vc-annotate`.\n\nEach line shows the commit's short id, its date and its author before the file's text, red the newest of the file's commits to blue the oldest, magenta what no commit has. git is given the buffer's text as it is now, so a line changed and not yet committed says `uncommitted`. With a prefix argument, `C-u C-x v g`, the file as a revision read in a prompt holds it. It runs git, so only in a trusted project, and never for a file that may hold secrets. `RET` there goes to the line in the file, `v` shows or hides the columns, `g` reads it again; the person's save of the file reads it again too.",
        ArgSpec::TextOnPrefix {
            prompt: "Annotate revision: ",
            history: "review-revision",
        },
        Reach::Person,
        annotate
    ),
    command!(
        "git-annotate-visit",
        "In an annotation, go to the line at the primary cursor in the file's buffer (`RET`), saying when the lines may differ.",
        ArgSpec::None,
        Reach::Person,
        visit
    ),
    command!(
        "git-annotate-toggle-columns",
        "In an annotation, show or hide the columns before each line's text (`v`).",
        ArgSpec::None,
        Reach::Person,
        toggle_columns
    ),
    command!(
        "git-annotate-refresh",
        "In an annotation, read it again (`g`): of the buffer's text as it is now, or of the revision it shows.",
        ArgSpec::None,
        Reach::Person,
        refresh
    ),
];

/// The annotation the selected window shows, or why the command means nothing here.
fn annotation(ctx: &Ctx<'_>) -> Result<BufferId, CommandError> {
    super::super::not_in_prompt(ctx)?;
    let (window, buffer) = ctx.editor.current();
    if buffer.mode() != Mode::GitBlame || ctx.editor.git_blame_of(window.buffer()).is_none() {
        return Err(CommandError::new("Not in an annotation"));
    }
    Ok(window.buffer())
}

fn annotate(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    // A revision read in the prompt `C-u` opened, over the file's window.
    let target = if let Some(answer) = ctx.answer() {
        super::super::refuse_secret_answer(
            ctx,
            "A revision holding what may be secret is not given to git",
        )?;
        let answer = answer.trim().to_owned();
        if answer.is_empty() {
            return Err(CommandError::new("No revision was named"));
        }
        BlameTarget::Revision(answer)
    } else {
        super::super::not_in_prompt(ctx)?;
        BlameTarget::Buffer
    };
    let buffer = ctx.editor.tiled().0.buffer();
    if (ctx.editor.buffer(buffer)).is_none_or(|file| file.path().is_none()) {
        return Err(CommandError::new("This buffer visits no file"));
    }
    ctx.editor.request_git(GitRequest::Blame { buffer, target });
    ctx.request_redraw();
    Ok(())
}

fn act(ctx: &mut Ctx<'_>, act: BlameAct) -> Result<(), CommandError> {
    let buffer = annotation(ctx)?;
    let line = super::point_line(ctx);
    ctx.editor
        .request_git(GitRequest::BlameAct { buffer, act, line });
    ctx.request_redraw();
    Ok(())
}

fn visit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, BlameAct::Visit)
}

fn toggle_columns(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, BlameAct::ToggleColumns)
}

fn refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    act(ctx, BlameAct::Refresh)
}

#[cfg(test)]
mod tests;
