//! The issue space commands (ADR 0136, step 1b): making a space for an issue, adding and
//! taking out its repositories, closing and reopening it, renaming it, and its instructions
//! and directory; and `spaces-mode`, which turns spaces off and on (ADR 0194). Each but `space-new`, `space-close` and `space-reopen` acts on the space in
//! front; the host does the work, its disk work on the sessions worker.
//!
//! Must not depend on: winit, the GPU or `bindings`; a command sees only the host-owned state
//! and asks the host.
//!
//! Every one is `Person`: a space's repositories become an orchestrator's `--add-dir` (step 3),
//! its description is the person's words that orchestrator is given, closing a space stops
//! its idle sessions, and showing its directory makes it and puts a listing in front of the
//! person's keys after the command, where the agent channel's guards no longer see it.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, SessionRequest, SpaceRequest};

/// The list `space-add-repo` completes over: the repositories oso knows, by path.
pub const REPOSITORIES_LIST: &str = "space-repositories";

/// The list `space-new`'s repository prompt completes over: the main checkouts oso knows, the
/// selected buffer's first, then [`ANOTHER_DIRECTORY`].
pub const NEW_REPOSITORIES_LIST: &str = "space-new-repositories";

/// The last row of `space-new`'s repository prompt, which opens a directory's prompt instead.
pub const ANOTHER_DIRECTORY: &str = "Another directory\u{2026}";

/// The command whose prompt reads a new space's repository, which the host opens for
/// `space-new` (ADR 0136, as amended 2026-12-16).
pub const SPACE_NEW_REPOSITORY: &str = "space-new-repository";

/// The command whose prompt reads a new space's repository as a directory's path, with
/// completion, which the host opens for [`ANOTHER_DIRECTORY`].
pub const SPACE_NEW_DIRECTORY: &str = "space-new-directory";

/// The list `space-remove-repo` completes over: the repositories of the space in front.
pub const MEMBERS_LIST: &str = "space-members";

/// The command whose prompt reads a space's new display name, which the host opens for
/// `space-rename` with the space's name in it (ADR 0159).
pub const SPACE_RENAME_TO: &str = "space-rename-to";

/// The command whose prompt reads a space's issue, which the host opens for `space-new` and for
/// `space-set-issue` (ADR 0275).
pub const SPACE_ISSUE_TO: &str = "space-issue-to";

/// The command whose prompt reads the space `M` moves a worktree to (ADR 0275, step 9).
pub const WORKTREE_MOVE_TO: &str = "worktree-move-to";

/// The prompt `M` opens on a session's own row; its answer goes the same way.
pub const SESSION_MOVE_TO: &str = "session-move-to";

/// Where `M` may move what it asks about: the open spaces and `no space`, set as it asks.
pub const MOVES_LIST: &str = "moves";

/// The list `space-reopen` completes over: the archived spaces.
pub const ARCHIVED_LIST: &str = "spaces-archived";

/// The list `space-close` completes over: the open spaces, the one in front first.
pub const CLOSE_LIST: &str = "spaces-open";

/// Whether the prompt of a command over `list` takes any text as its answer, not only a
/// candidate's: a repository's path need not be one oso knows yet.
pub fn listed_takes_input(list: &str) -> bool {
    list == REPOSITORIES_LIST || list == NEW_REPOSITORIES_LIST
}

/// What a command that needs spaces says while they are off (ADR 0194).
pub const SPACES_OFF: &str = "Spaces are off; C-c t s turns them on";

/// The commands refused while spaces are off, before any prompt they read opens (ADR 0194):
/// `*Spaces*`, a space switch, and the space commands but `space-confirm`, which answers a
/// question oso already asked.
const NEED_SPACES: &[&str] = &[
    "sessions",
    "sessions-select",
    "space-switch",
    "space-session-switch",
    "space-new",
    "space-add-repo",
    SPACE_NEW_REPOSITORY,
    SPACE_NEW_DIRECTORY,
    "space-remove-repo",
    "space-use-repo",
    "space-close",
    "space-reopen",
    "space-rename",
    "space-toggle-permanent",
    SPACE_RENAME_TO,
    "space-set-issue",
    SPACE_ISSUE_TO,
    WORKTREE_MOVE_TO,
    SESSION_MOVE_TO,
    "space-instructions",
    "space-orchestrator-start",
    "space-orchestrator-replace",
    "space-directory",
    "space-pulls",
];

/// Whether the command called `name` is refused while spaces are off, as [`SPACES_OFF`]
/// says.
pub fn needs_spaces(name: &str) -> bool {
    NEED_SPACES.contains(&name)
}

/// The space commands.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "spaces-mode",
        doc: "Turn spaces off, or on again, at once.

Off, `*Spaces*` is hidden and the frame shows the plain side's windows, `*scratch*` alone the first time: files, windows and buffers, with no space in front. On again, the spaces' windows come back as they were left, and `*Spaces*` with them unless you hid it; off again, the plain side's do. Sessions run on either way. A positive prefix argument turns spaces on, zero or a negative one off. `[spaces] enabled` sets them at oso's start.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: spaces_mode,
        state: Some(spaces_on),
    },
    Command {
        name: "space-new",
        doc: "Make a space for what you describe, enter it, and start its orchestrator.

A space is the workplace of one piece of work: its repositories, their worktrees and sessions, and its own windows and directory. After the description and the issue, its first repository is read, with completion over the main checkouts oso knows, the selected buffer's first, so that `RET` takes it; any repository's path may be typed, and `Another directory…` reads one with completion as `C-x C-f` does. One oso does not trust is asked about first: `y` trusts it, and `n` makes no space. The space gets a display name you can change with `space-rename`, and a slug that never changes: its directory and its orchestrator's name. Its orchestrator is told the description; with no trusted repository it starts with none, and `space-orchestrator-start` starts it again if its start fails. `space-add-repo` adds more repositories.",
        args: ArgSpec::Text {
            prompt: "Describe the space:",
            history: "space-description",
        },
        reach: Reach::Person,
        run: space_new,
        state: None,
    },
    Command {
        name: "space-add-repo",
        doc: "Add a repository to the space in front, read with completion over the repositories oso knows, or as a path.

It must be a repository's main checkout, not a worktree. A repository oso does not trust is added, but its worktrees and agents' starts wait for trust.",
        args: ArgSpec::Listed {
            list: REPOSITORIES_LIST,
            prompt: "Add repository:",
            history: "space-repository",
        },
        reach: Reach::Person,
        run: space_add_repo,
        state: None,
    },
    Command {
        name: SPACE_NEW_REPOSITORY,
        doc: "Give the space `space-new` is making the repository read in its prompt, with completion over the main checkouts oso knows, or as a path; `Another directory…` reads a directory's path instead.",
        args: ArgSpec::Listed {
            list: NEW_REPOSITORIES_LIST,
            prompt: "Repository for the space:",
            history: "space-repository",
        },
        reach: Reach::Person,
        run: space_add_repo,
        state: None,
    },
    Command {
        name: SPACE_NEW_DIRECTORY,
        doc: "Give the space `space-new` is making the repository at the directory read in its prompt, with completion as `C-x C-f` reads a path.",
        args: ArgSpec::Directory {
            prompt: "Repository directory:",
            history: "space-repository",
        },
        reach: Reach::Person,
        run: space_add_repo,
        state: None,
    },
    Command {
        name: "space-remove-repo",
        doc: "Take a repository out of the space in front, read with completion.

It is refused while a session of the space runs in it. Its worktrees stay.",
        args: ArgSpec::Listed {
            list: MEMBERS_LIST,
            prompt: "Remove repository:",
            history: "space-member",
        },
        reach: Reach::Person,
        run: space_remove_repo,
        state: None,
    },
    Command {
        name: "space-use-repo",
        doc: "Choose the repository of the space in front that commands needing a project use from its orchestrator's buffer, read with completion.

The orchestrator runs in the space's own directory, in no repository: with one trusted repository the space needs no choice; with several, `session-worktree`, `worktree-list` and `worktree-remove` there use the one chosen here, which must be trusted. A buffer of that repository must be open, as for its row in `*Spaces*`.",
        args: ArgSpec::Listed {
            list: MEMBERS_LIST,
            prompt: "Use repository:",
            history: "space-member",
        },
        reach: Reach::Person,
        run: space_use_repo,
        state: None,
    },
    Command {
        name: "space-close",
        doc: "Archive a space, read with completion over the open ones, the one in front first, so that `RET` alone closes it.

It is refused while a session of the space is working or needs input. Its idle sessions are stopped; its worktrees, branches and directory are kept. Closing a space that is not in front leaves the one in front, and its windows, as they are. `space-reopen` opens it again. In `*Spaces*`, `A` on a space's row closes it.",
        args: ArgSpec::Listed {
            list: CLOSE_LIST,
            prompt: "Close space:",
            history: "space",
        },
        reach: Reach::Person,
        run: space_close,
        state: None,
    },
    Command {
        name: "space-reopen",
        doc: "Open an archived space again, read with completion, and enter it. Its sessions stay stopped.",
        args: ArgSpec::Listed {
            list: ARCHIVED_LIST,
            prompt: "Reopen space:",
            history: "space",
        },
        reach: Reach::Person,
        run: space_reopen,
        state: None,
    },
    Command {
        name: "space-rename",
        doc: "Give the space in front a new display name: any text, wide characters and emoji too, unlike every other space's.

The prompt holds its name now, and `M-p` empties it. Its slug stays: its directory, its orchestrator's name, and what agents call it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_rename,
        state: None,
    },
    Command {
        name: "space-toggle-permanent",
        doc: "Mark the space in front permanent, or no longer: a space that lasts, such as one that coordinates others, beside the spaces made for one issue.

`*Spaces*` lists permanent spaces first, each saying so. No agent closes one: `space_close` is refused. Your own `space-close`, and `A` on its row, ask first. Its sessions are stopped and tidied as any space's.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_toggle_permanent,
        state: None,
    },
    Command {
        name: "space-enter-duplicate",
        doc: "Enter the space the question of a `space-new` that duplicates it named, reopening it if it is closed: that question's `n`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_enter_duplicate,
        state: None,
    },
    Command {
        name: "space-set-issue",
        doc: "Set the issue of the space in front, or clear it with an empty answer.

It may be an issue's or pull request's address, `OWNER/REPO#N`, `#N` (read against the space's first repository's remote on GitHub), or any other text, such as a tracker's key, kept as typed. oso never fetches it: `o` on the space's row in `*Spaces*` opens its address, for `github.com` or the host `GH_HOST` names only. Its slug stays; its display name's `#N` changes unless you renamed the space.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_set_issue,
        state: None,
    },
    Command {
        name: SPACE_ISSUE_TO,
        doc: "Give the space `space-set-issue` or `space-new` asked about the issue read in its prompt; empty for none.",
        args: ArgSpec::Text {
            prompt: "Issue (RET for none): ",
            history: "space-issue",
        },
        reach: Reach::Person,
        run: space_issue_to,
        state: None,
    },
    Command {
        name: WORKTREE_MOVE_TO,
        doc: "Move the worktree `M` asked about to the open space read in its prompt, with completion, or to `no space`.",
        args: ArgSpec::Listed {
            list: MOVES_LIST,
            prompt: "Move worktree to space:",
            history: "space",
        },
        reach: Reach::Person,
        run: worktree_move_to,
        state: None,
    },
    Command {
        name: SESSION_MOVE_TO,
        doc: "Move the session `M` asked about to the open space read in its prompt, with completion, or to `no space`.",
        args: ArgSpec::Listed {
            list: MOVES_LIST,
            prompt: "Move session to space:",
            history: "space",
        },
        reach: Reach::Person,
        run: worktree_move_to,
        state: None,
    },
    Command {
        name: SPACE_RENAME_TO,
        doc: "Give the space `space-rename` asked about the display name read in its prompt.",
        args: ArgSpec::Text {
            prompt: "Rename space to: ",
            history: "space-name",
        },
        reach: Reach::Person,
        run: space_rename_to,
        state: None,
    },
    Command {
        name: "space-instructions",
        doc: "Edit the instructions of the space in front: the goal, in your words, that its orchestrator is given.

They are kept in oso's state directory, never in the space's own directory or a repository.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_instructions,
        state: None,
    },
    Command {
        name: "space-orchestrator-start",
        doc: "Start the orchestrator of the space in front, in the space's own directory: the session you talk to about the issue, which works through sessions in worktrees of the space's repositories.

It is told the space's repositories, description and instructions, and given each trusted repository as a working directory. With a prefix argument, a space directory that is gone is made again, empty, at its place.",
        args: ArgSpec::Count,
        reach: Reach::Person,
        run: space_orchestrator_start,
        state: None,
    },
    Command {
        name: "space-orchestrator-replace",
        doc: "Replace the orchestrator of the space in front by a new one, which takes over from it.

It is refused while the orchestrator works or needs input. The old one is stopped and kept, stopped, as `NAME-was-N`; once it ended, the new one starts under the space's name, told to read `handoff.md` first, where the old one's transcript is, and the space's sessions. With no `handoff.md` in the space's directory, it asks first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_orchestrator_replace,
        state: None,
    },
    Command {
        name: "space-confirm",
        doc: "Do what the space question just answered with y offers: paste `/add-dir` into the space's orchestrator, not sent, replace its orchestrator, or resume it for a review's question (ADR 0163).",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_confirm,
        state: None,
    },
    Command {
        name: "space-directory",
        doc: "List the directory of the space in front, where its orchestrator works, making it first if it has none.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: space_directory,
        state: None,
    },
];

/// `spaces-mode`: none toggles, a positive prefix argument turns spaces on, and zero or a
/// negative one off, as Emacs's minor modes read it.
fn spaces_mode(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    let on = args.raw().map(|_| args.count() > 0);
    ctx.editor.request_session(SessionRequest::SpacesMode(on));
    Ok(())
}

/// Whether spaces are on, for the toggles menu's `[x]`.
fn spaces_on(editor: &Editor) -> bool {
    editor.spaces_on()
}

/// Asks the host for `request`.
fn ask(ctx: &mut Ctx<'_>, request: SpaceRequest) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    ctx.editor.request_session(SessionRequest::Spaces(request));
    Ok(())
}

/// The prompt's answer, which must not be empty.
fn answer(ctx: &Ctx<'_>, none: &str) -> Result<String, CommandError> {
    super::super::not_in_prompt(ctx)?;
    match ctx.answer().map(str::trim) {
        Some(answer) if !answer.is_empty() => Ok(answer.to_owned()),
        _ => Err(CommandError::new(none.to_owned())),
    }
}

fn space_new(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let description = answer(ctx, "No description")?;
    // Its orchestrator is given it, and agents read it (ADR 0159).
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "A description holding what may be secret is not kept".to_owned(),
        ));
    }
    ask(ctx, SpaceRequest::New(description))
}

fn space_add_repo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let repository = answer(ctx, "No repository")?;
    ask(ctx, SpaceRequest::AddRepo(repository))
}

fn space_remove_repo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx, "No repository")?;
    ask(ctx, SpaceRequest::RemoveRepo(name))
}

fn space_use_repo(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx, "No repository")?;
    ask(ctx, SpaceRequest::UseRepo(name))
}

fn space_close(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx, "No space")?;
    ask(ctx, SpaceRequest::Close(name))
}

fn space_reopen(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let name = answer(ctx, "No space")?;
    ask(ctx, SpaceRequest::Reopen(name))
}

fn space_toggle_permanent(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::TogglePermanent)
}

fn space_rename(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::AskRename)
}

fn space_rename_to(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let display = answer(ctx, "No name")?;
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "A name holding what may be secret is not kept".to_owned(),
        ));
    }
    ask(ctx, SpaceRequest::Rename(display))
}

fn space_enter_duplicate(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::EnterDuplicate)
}

fn space_set_issue(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::AskIssue)
}

fn worktree_move_to(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    match ctx.answer().map(str::trim) {
        Some(name) if !name.is_empty() => ask(ctx, SpaceRequest::MoveWorktree(name.to_owned())),
        _ => Err(CommandError::new("No space")),
    }
}

fn space_issue_to(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "An issue holding what may be secret is not kept".to_owned(),
        ));
    }
    let issue = ctx.answer().unwrap_or_default().trim().to_owned();
    ask(ctx, SpaceRequest::Issue(issue))
}

fn space_instructions(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::Instructions)
}

fn space_orchestrator_start(ctx: &mut Ctx<'_>, args: Args) -> Result<(), CommandError> {
    let remake_directory = args.raw().is_some();
    ask(ctx, SpaceRequest::StartOrchestrator { remake_directory })
}

fn space_orchestrator_replace(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::ReplaceOrchestrator)
}

fn space_confirm(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    if !ctx.confirmed() {
        return Err(CommandError::new("The space's question answers this"));
    }
    ask(ctx, SpaceRequest::Confirmed)
}

fn space_directory(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ask(ctx, SpaceRequest::Directory)
}

#[cfg(test)]
mod tests;
