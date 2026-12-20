//! A space's pull requests (ADR 0243): `space-pulls` lists those the space in front's worktrees
//! opened in `*pulls: SPACE*`, a float, every open space's with `C-u`, and the list's own keys
//! open the one its bar is on in the browser area, copy its address, show it in `*pr: #N*`, read
//! them again and switch to every space's. The host keeps the record and runs `gh`, on the worktree jobs' threads.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host.
//!
//! Every one is `Person`: listing, `g` and `+` run `gh`, opening shows a page, copying writes
//! the clipboard, and `D` forgets what the space waits on. An agent reads none of the list, as
//! any float's buffer is withheld from it; `space_status` gives an orchestrator its space's.

use oso_core::buffer::Mode;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, PullAct, SessionRequest, SpaceRequest};

/// Key sequences and the commands they run in `*pulls: SPACE*`, above the float's, whose `q`,
/// `C-g` and scrolling keys it keeps. The motions go from pull request to pull request.
pub const KEYS: &[(&str, &str)] = &[
    ("RET", "space-pull-open"),
    ("o", "space-pull-open"),
    ("w", "space-pull-copy-link"),
    ("y", "space-pull-copy-link"),
    ("v", "space-pull-view"),
    ("+", "space-pull-add"),
    ("D", "space-pull-remove"),
    ("g", "space-pulls-refresh"),
    ("a", "space-pulls-all"),
    ("n", "next-line"),
    ("p", "previous-line"),
    ("C-n", "next-line"),
    ("C-p", "previous-line"),
    ("<down>", "next-line"),
    ("<up>", "previous-line"),
    ("?", "describe-mode"),
];

/// The host's list of the repositories `+` adds from: each by its name, with the name of the
/// `*pulls*` buffer of its space.
pub const PULL_REPOSITORIES: &str = "space-pull-repositories";
/// The most characters of the repositories' names that `+`'s prompt says.
const NAMES_SAID: usize = 60;

/// The label of `space-pull-add`'s prompt, if the list in front is of a space of several
/// repositories: it names them.
pub(crate) fn prompt_label(editor: &Editor, name: &str) -> Option<String> {
    if name != "space-pull-add" {
        return None;
    }
    let list = editor.buffer(editor.buffer_float()?)?.name();
    let offered = editor.listed_candidates(PULL_REPOSITORIES);
    let names: Vec<&str> = (offered.iter())
        .filter(|repository| repository.annotation() == list)
        .map(Candidate::text)
        .collect();
    (names.len() > 1).then(|| {
        let names = crate::git::printable(&names.join(", "), NAMES_SAID);
        format!("Add pull request (REPO#NUMBER or its URL; REPO: {names}): ")
    })
}

/// The pull request commands of spaces.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "space-pulls",
        doc: "List the pull requests the space in front's worktrees opened, in `*pulls: SPACE*`, a float.

In groups: the open ones, the merged ones that have not landed, and those that landed or were closed, newest first, each with the worst of its checks, its title, its state, the session that worked there (or its worktree's directory, `(gone)` once removed) and its branch. What oso kept shows at once; the space's repositories are read again with `gh` if they were not in the last minute. With `C-u`, every open space's, grouped by space. In the list, `n` and `p` go to the next pull request and the previous one, `RET` and `o` open it in the browser area, `w` and `y` copy its address, `v` shows it in `*pr: #N*`, `D` forgets it, `+` adds one, `g` reads them again, `a` switches to every open space's and back, and `q` closes the list. So do `RET` and `v`, and any key the list does not have, which then does what it does in the window beneath.",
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
        name: "space-pulls-all",
        doc: "In `*pulls: SPACE*`, list every open space's pull requests, or from there the space in front's again (`a`).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pulls_all,
        state: None,
    },
    Command {
        name: "space-pull-open",
        doc: "In `*pulls: SPACE*`, open the pull request at point (`RET`, `o`).

The list closes, and it opens in the browser area, the selection staying where it was before the list; in a build without oso's browser, with the system's browser. The address is oso's own, built from the repository and the number, never one `gh` gave.",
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
        doc: "In `*pulls: SPACE*`, show the pull request at point in `*pr: #N*` (`v`), with its checks and threads, and close the list.

It needs a trusted project of its repository, as `*pr: #N*` runs `gh` there.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_pull_view,
        state: None,
    },
    Command {
        name: "space-pull-add",
        doc: "In `*pulls: SPACE*`, add a pull request the space waits on that oso did not find from its worktrees' branches (`+`).

Such as the one that carries develop into main, or one in a repository of the space where it holds no worktree. Type its number, or `REPO#NUMBER` where the space has more than one repository, `REPO` its name as `*Spaces*` shows it, its name on GitHub or `OWNER/REPO`; or paste the pull request's address. The prompt names the repositories. oso reads it once with `gh pr view` in that repository, which must be trusted, and keeps it with the others: read again while open, judged landed once merged, and counted toward the space's finish. Why one was not added stands in the list until the next `+` or `g`.",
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

/// Asked in every space's list, the host goes back to the space in front's.
fn space_pulls_all(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    in_list(ctx, SpaceRequest::Pulls { all: true })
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

#[cfg(test)]
mod tests;
