//! A space's pull requests (ADR 0243): `space-pulls` lists those the space in front's worktrees
//! opened in `*pulls: SPACE*`, every open space's with `C-u`, and the list's own keys open the
//! one at point in the browser area, copy its address, show it in `*pr: #N*` and read them
//! again. The host keeps the record and runs `gh`, on the worktree jobs' threads.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host.
//!
//! Every one is `Person`: listing, `g` and `+` run `gh`, opening shows a page, copying writes
//! the clipboard, and `D` forgets what the space waits on. An agent reads the list's buffer through `text`, as data.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{PullAct, SessionRequest, SpaceRequest};

/// Key sequences and the commands they run in `*pulls: SPACE*`, as `*pull requests: NAME*` has
/// them.
pub const KEYS: &[(&str, &str)] = &[
    ("RET", "space-pull-open"),
    ("o", "space-pull-open"),
    ("w", "space-pull-copy-link"),
    ("y", "space-pull-copy-link"),
    ("v", "space-pull-view"),
    ("+", "space-pull-add"),
    ("D", "space-pull-remove"),
    ("g", "space-pulls-refresh"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("q", "quit-window"),
    ("?", "space-pulls-keys"),
];

/// What `?` says in `*pulls: SPACE*`.
pub const KEYS_SAID: &str = "RET/o open in the browser area  w/y copy its address  v *pr: #N*  \
     + add one  D forget it  g read again  q quit";

/// The pull request commands of spaces.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "space-pulls",
        doc: "List the pull requests the space in front's worktrees opened, in `*pulls: SPACE*`.

Open ones come first, then the others, newest first, each with its branch, the session that worked there (or its worktree's directory, `(gone)` once removed) and its title. What oso kept shows at once; the space's repositories are read again with `gh` if they were not in the last minute. With `C-u`, every open space's, grouped by space. In the list, `RET` and `o` open the pull request at point in the browser area, `w` and `y` copy its address, `v` shows it in `*pr: #N*`, and `g` reads them again.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: space_pulls,
        state: None,
    },
    Command {
        name: "space-pulls-refresh",
        doc: "In `*pulls: SPACE*`, read the pull requests again (`g`).

At most once a minute for a repository: sooner, it says when it may. It has a name of its own so that `M-x` offers `space-pulls` everywhere.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pulls_refresh,
        state: None,
    },
    Command {
        name: "space-pull-open",
        doc: "In `*pulls: SPACE*`, open the pull request at point (`RET`, `o`).

It opens in the browser area, the selection staying in the list; in a build without oso's browser, with the system's browser. The address is oso's own, built from the repository and the number, never one `gh` gave.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pull_open,
        state: None,
    },
    Command {
        name: "space-pull-copy-link",
        doc: "In `*pulls: SPACE*`, copy the address of the pull request at point (`w`, `y`).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pull_copy_link,
        state: None,
    },
    Command {
        name: "space-pull-view",
        doc: "In `*pulls: SPACE*`, show the pull request at point in `*pr: #N*` (`v`), with its checks and threads.

It needs a trusted project of its repository, as `*pr: #N*` runs `gh` there.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pull_view,
        state: None,
    },
    Command {
        name: "space-pull-add",
        doc: "In `*pulls: SPACE*`, add a pull request the space waits on that oso did not find from its worktrees' branches (`+`).

Such as the one that carries develop into main, or one in a repository of the space where it holds no worktree. Type its number, or `REPO#NUMBER` where the space has more than one repository, `REPO` its name as `*Spaces*` shows it. oso reads it once with `gh pr view` in that repository, which must be trusted, and keeps it with the others: read again while open, judged landed once merged, and counted toward the space's finish.",
        args: ArgSpec::Text {
            prompt: "Add pull request (NUMBER or REPO#NUMBER):",
            history: "space-pull-add",
        },
        reach: Reach::Person,
        run: space_pull_add,
        state: None,
    },
    Command {
        name: "space-pull-remove",
        doc: "In `*pulls: SPACE*`, forget the pull request at point (`D`).

It leaves the space's record, and GitHub is not touched. One found from a worktree's branch comes back at the next read; one added with `+` does not.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pull_remove,
        state: None,
    },
    Command {
        name: "space-pulls-keys",
        doc: "In `*pulls: SPACE*`, say the list's keys (`?`).",
        args: ArgSpec::None,
        reach: Reach::Look,
        run: space_pulls_keys,
        state: None,
    },
];

fn ask(ctx: &mut Ctx<'_>, request: SpaceRequest) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::Spaces(request));
    Ok(())
}

/// Asks `request` of the list, if the selected buffer is one.
fn in_list(ctx: &mut Ctx<'_>, request: SpaceRequest) -> Result<(), CommandError> {
    if ctx.editor.current().1.mode() != Mode::SpacePulls {
        return Err(CommandError::new("Not in a *pulls* buffer"));
    }
    ask(ctx, request)
}

fn space_pulls(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let all = args.raw().is_some();
    ask(ctx, SpaceRequest::Pulls { all })
}

fn space_pulls_refresh(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx, SpaceRequest::PullsRefresh)
}

fn space_pull_open(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx, SpaceRequest::Pull(PullAct::Open))
}

fn space_pull_copy_link(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx, SpaceRequest::Pull(PullAct::CopyLink))
}

fn space_pull_view(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx, SpaceRequest::Pull(PullAct::View))
}

fn space_pull_add(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let typed = match ctx.answer().map(str::trim) {
        Some(typed) if !typed.is_empty() => typed.to_owned(),
        _ => return Err(CommandError::new("No pull request")),
    };
    in_list(ctx, SpaceRequest::PullAdd(typed))
}

fn space_pull_remove(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx, SpaceRequest::Pull(PullAct::Forget))
}

fn space_pulls_keys(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.message(KEYS_SAID);
    Ok(())
}

#[cfg(test)]
mod tests;
