//! Source control's commands for tags (ADR 0127, step 3c): the tag menu's heads, the prompts
//! they open in turn, and the question before each act.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command asks the host, which lists the
//! tags and remotes and runs git on the repository's own thread. Every command here is
//! `Person`: each makes the host run git, pushing to a remote for two of them, or answers a
//! prompt or a question that does (ADR 0085). No agent pushes a tag or deletes one.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{GitRequest, TagAction};

use super::request;

/// The list of local tags the host gives a tag's head.
pub const TAGS_LIST: &str = "git-tags";
/// The list of remotes the host gives a push or a remote's delete, when there are several.
pub const TAG_REMOTES_LIST: &str = "git-tag-remotes";

/// Whether the prompt over `list` takes what is typed: a tag's, as a remote's delete may name a
/// tag this repository has not.
pub fn listed_takes_input(list: &str) -> bool {
    list == TAGS_LIST
}

macro_rules! command {
    ($name:literal, $doc:literal, $args:expr, $run:ident) => {
        Command {
            name: $name,
            doc: $doc,
            args: $args,
            reach: Reach::Person,
            run: $run,
            state: None,
        }
    };
}

/// The commands of tags.
pub const COMMANDS: &[Command] = &[
    command!(
        "git-tag-delete",
        "In a git status, delete a local tag read in a prompt (the tag menu's `k`).\n\nIt asks first, naming the tag and its id, and gives git that id, so that a tag that moved since is not deleted. A remote the tag was pushed to keeps it: `t K` deletes it there.",
        ArgSpec::None,
        delete
    ),
    command!(
        "git-tag-push",
        "In a git status, push a tag read in a prompt to a remote (the tag menu's `p`).\n\nWith several remotes it asks which. It asks first, naming the tag, its id and the remote, then runs `git push REMOTE refs/tags/NAME` with the repository's hooks; it never forces, so a remote that has the tag on another object keeps it.",
        ArgSpec::None,
        push
    ),
    command!(
        "git-tag-delete-remote",
        "In a git status, delete a tag from a remote (the tag menu's `K`): its name read in a prompt, local tags listed and any name taken.\n\nWith several remotes it asks which. oso asks the remote for the tag's id, then asks first, naming the tag, that id and the remote; the delete leases that id, so that a tag that moved there since is not deleted.",
        ArgSpec::None,
        delete_remote
    ),
    command!(
        "git-tag-pick",
        "Act on the tag read in a prompt: what the tag menu's heads ask.",
        ArgSpec::Listed {
            list: TAGS_LIST,
            prompt: "Tag: ",
            history: "git-tag",
        },
        picked
    ),
    command!(
        "git-tag-remote",
        "Push the tag to, or delete it from, the remote read in a prompt: what `t p` and `t K` ask with several remotes.",
        ArgSpec::Listed {
            list: TAG_REMOTES_LIST,
            prompt: "Remote: ",
            history: "git-tag-remote",
        },
        remote
    ),
    command!(
        "git-tag-confirmed",
        "Delete, push or delete from the remote the tag the question before it named, after `y` to it.",
        ArgSpec::None,
        confirmed
    ),
];

fn ask(ctx: &mut Ctx<'_>, action: TagAction) -> Result<(), CommandError> {
    request(ctx, |buffer| GitRequest::Tag { buffer, action })
}

fn delete(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TagAction::Delete)
}

fn push(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TagAction::Push)
}

fn delete_remote(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, TagAction::DeleteRemote)
}

/// The answer read, trimmed, or why there is none or it is refused.
fn answer(ctx: &Ctx<'_>) -> Result<String, CommandError> {
    super::super::refuse_secret_answer(
        ctx,
        "A tag or remote holding what may be secret is not given to git",
    )?;
    let answer = ctx.answer().unwrap_or_default().trim().to_owned();
    if answer.is_empty() {
        return Err(CommandError::new("Nothing was named"));
    }
    Ok(answer)
}

fn picked(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let answer = answer(ctx)?;
    ask(ctx, TagAction::Picked(answer))
}

fn remote(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let answer = answer(ctx)?;
    ask(ctx, TagAction::Remote(answer))
}

fn confirmed(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new("Nothing was asked about: t asks"));
    }
    ask(ctx, TagAction::Confirmed)
}

#[cfg(test)]
mod tests;
