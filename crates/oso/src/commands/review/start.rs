//! Starting a review in a space whose orchestrator is recorded (ADR 0163, ADR 0322):
//! `review-layout`'s menu there opens `review-start`'s menu, what of the space's trusted
//! repositories to review: a pull request of the space (`review-space-pull-request`), a
//! worktree (`review-worktree`) or this checkout (`review-checkout`). Each row names its
//! repository, and each step only names its answer to the host, which holds what each row and
//! root is.
//!
//! Must not depend on: `app`, `dispatch` or winit; the host finds the projects off the UI
//! thread and opens each next step.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{ReviewRequest, ReviewStart};

/// The list `review-space-pull-request` completes over: the space in front's pull requests, of
/// its trusted repositories, as `NAME #N`.
pub const REVIEW_SPACE_PULLS_LIST: &str = "review-space-pulls";
/// The history of that prompt's answers, which tells the host that it is open.
pub const REVIEW_SPACE_PULLS_HISTORY: &str = "review-space-pull-request";
/// The built-in menu of what of a space's repository to review.
pub const REVIEW_START_MENU: &str = "review-start";
/// The list `review-worktree` completes over: the worktrees of the space's trusted
/// repositories, by path, each with its repository's name.
pub const REVIEW_WORKTREES_LIST: &str = "review-worktrees";

/// The commands of a start in a space.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "review-space-pull-request",
        doc: "Review a pull request of the space in front, read with completion: `review-start`'s `p`, in a space whose orchestrator is recorded.\n\nIt lists the space's pull requests, as `*pulls: SPACE*` keeps them, of its trusted repositories, open ones first, each as `NAME #N` with its state, branch and title. As it opens, it reads them from GitHub again, each repository at most once a minute, and says so meanwhile; the rows kept can be picked at once. A number typed is taken too: `N` or `#N` of the selected buffer's repository, else the one `space-use-repo` chose, else the only one; `NAME #N` of the repository NAME. The review opens on the worktree its head is checked out in, else on the repository's main checkout, which the echo area says.",
        args: ArgSpec::Listed {
            list: REVIEW_SPACE_PULLS_LIST,
            prompt: "Review pull request (a row, or #N):",
            history: REVIEW_SPACE_PULLS_HISTORY,
        },
        reach: Reach::Person,
        run: review_space_pull_request,
        state: None,
    },
    Command {
        name: "review-worktree",
        doc: "Review a worktree of one of the space's trusted repositories, read with completion, each labelled with its repository: the review menu opens for it.",
        args: ArgSpec::Listed {
            list: REVIEW_WORKTREES_LIST,
            prompt: "Review worktree:",
            history: "review-worktree",
        },
        reach: Reach::Person,
        run: review_worktree,
        state: None,
    },
    Command {
        name: "review-checkout",
        doc: "Review this checkout: the selected buffer's worktree of one of the space's trusted repositories, else the one repository's main checkout, else a worktree read as `review-worktree` reads it. The review menu opens for it.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: review_checkout,
        state: None,
    },
];

/// The prompt's answer, which must not be empty.
fn answer(ctx: &Ctx<'_>, none: &str) -> Result<String, CommandError> {
    match ctx.answer().map(str::trim) {
        Some(answer) if !answer.is_empty() => Ok(answer.to_owned()),
        _ => Err(CommandError::new(none.to_owned())),
    }
}

fn start(ctx: &mut Ctx<'_>, step: ReviewStart) -> Result<(), CommandError> {
    ctx.editor.request_review(ReviewRequest::Start(step));
    ctx.request_redraw();
    Ok(())
}

fn review_space_pull_request(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let text = answer(ctx, "No pull request")?;
    start(ctx, ReviewStart::PullRequest(text))
}

/// Whether `list` takes what is typed as well as its rows: a number of the space's pull
/// requests' list.
pub(crate) fn listed_takes_input(list: &str) -> bool {
    list == REVIEW_SPACE_PULLS_LIST
}

/// Whether `list` keeps the order given: the space's pull requests, open ones first.
pub(crate) fn listed_in_given_order(list: &str) -> bool {
    list == REVIEW_SPACE_PULLS_LIST
}

fn review_worktree(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    let path = answer(ctx, "No worktree")?;
    start(ctx, ReviewStart::Worktree(path))
}

fn review_checkout(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::super::not_in_prompt(ctx)?;
    start(ctx, ReviewStart::Checkout)
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, Invocation};
    use oso_core::editor::{Editor, ReviewRequest, ReviewStart};

    use crate::commands::registry;

    /// Runs `name` with `answer` as its prompt's.
    fn run(editor: &mut Editor, name: &str, answer: Option<&str>) -> bool {
        let registry = registry();
        let id = registry.lookup(name).unwrap();
        let invocation = Invocation {
            answer,
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        registry.execute(id, &mut ctx, Args::NONE).is_ok()
    }

    #[test]
    fn each_step_names_its_answer_to_the_host() {
        let mut editor = Editor::default();
        assert!(run(
            &mut editor,
            "review-space-pull-request",
            Some(" front #7 ")
        ));
        assert!(run(&mut editor, "review-worktree", Some(" /w/front-wt ")));
        assert!(run(&mut editor, "review-checkout", None));
        assert_eq!(
            editor.take_review_requests(),
            [
                ReviewRequest::Start(ReviewStart::PullRequest("front #7".into())),
                ReviewRequest::Start(ReviewStart::Worktree("/w/front-wt".into())),
                ReviewRequest::Start(ReviewStart::Checkout),
            ]
        );
    }

    #[test]
    fn an_empty_answer_asks_nothing() {
        let mut editor = Editor::default();
        assert!(!run(&mut editor, "review-space-pull-request", Some("  ")));
        assert!(!run(&mut editor, "review-worktree", None));
        assert!(editor.take_review_requests().is_empty());
    }
}
