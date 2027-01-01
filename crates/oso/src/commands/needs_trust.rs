//! The commands that look at whether the project of the file they are given in is trusted (ADR 0114): most run
//! a program there and refuse unless it is, and a new session runs natively only if it is (ADR 0165). While oso
//! still reads the record of trusted projects, or looks for the file's project, that is not known, and they wait
//! (ADR 0361, "Before the project is known").
//!
//! Must not depend on: `app` or winit; the dispatcher holds them (`dispatch::project_wait`).
//!
//! - A command that runs nothing for a project is not here, so it never waits. A test runs every command and
//!   finds those that look at the trust.
//! - Runs, tests and the debugger wait by themselves (`oso_core::editor`'s `early`), as their requests do.
//! - Waiting trusts nothing: each command looks at the trust itself when it runs.

use oso_core::editor::Editor;

const NEEDS_TRUST: &[&str] = &[
    "claude",
    "flutter-pub-get",
    "flutter-run",
    "flutter-select-device",
    "git-annotate",
    "git-discarded",
    "git-graph",
    "git-graph-all",
    "git-graph-of",
    "git-graph-other",
    "git-pr-browse",
    "git-pr-checks",
    "git-pr-create",
    "git-pr-create-base",
    "git-pr-list",
    "git-pr-merge-commit",
    "git-pr-merge-rebase",
    "git-pr-merge-squash",
    "git-pr-view",
    "git-remove-stale-lock",
    "git-status",
    "github-issues",
    "preview-open",
    "review-branch",
    "review-commit",
    "review-mark-baseline",
    "review-pull-request",
    "review-range",
    "review-session",
    "review-staged",
    "review-uncommitted",
    "review-unstaged",
    "session-worktree",
    "swift-bind-xcode",
    "worktree-list",
    "worktree-list-refresh",
    "worktree-list-remove",
    "worktree-remove",
];

/// Whether the command called `name` looks at whether its file's project is trusted.
pub(crate) fn needs_trust(name: &str) -> bool {
    NEEDS_TRUST.contains(&name)
}

/// Whether the command called `name` cannot know yet whether its file's project is trusted.
pub(crate) fn waits(editor: &Editor, name: &str) -> bool {
    needs_trust(name) && editor.run_place_looked_for(editor.tiled().0.buffer())
}

#[cfg(test)]
mod tests {
    use oso_core::command::{Args, Ctx, Invocation};
    /// Those that the test below cannot see, as they say something else first here, and why they are right.
    const SAYS_ELSE: &[&str] = &[
        // No baseline is known before the trust is: with one it opens a review.
        "review-session",
        // Only in a file of Swift or Kotlin, and this one is Rust's.
        "preview-open",
    ];
    /// Those that look at the trust and need no wait.
    const NO_WAIT: &[&str] = &[
        // While the record is unread it says so.
        "untrust-project",
        // The `y` of a question that oso asks only where the project is trusted.
        "preview-draw-project",
    ];

    use oso_core::editor::{
        Editor, FlutterRequest, PreviewRequest, ReviewRequest, ServerRequest, SessionRequest,
        XcodeRequest,
    };

    use super::{NEEDS_TRUST, needs_trust, waits};
    use crate::commands::registry;
    use crate::commands::review::tests::in_project;

    /// Whether what a command asked of the host is refused there where the project is not trusted.
    fn host_looks_at_the_trust(editor: &mut Editor) -> bool {
        let git = !editor.take_git_requests().is_empty();
        let review = (editor.take_review_requests().iter()).any(|asked| {
            matches!(
                asked,
                ReviewRequest::Open { .. } | ReviewRequest::Baseline { .. }
            )
        });
        let flutter = (editor.take_flutter_requests().iter()).any(|asked| {
            matches!(
                asked,
                FlutterRequest::Run { .. }
                    | FlutterRequest::PubGet { stop: false, .. }
                    | FlutterRequest::SelectDevice { .. }
            )
        });
        let xcode = (editor.take_server_requests().iter())
            .any(|asked| matches!(asked, ServerRequest::Xcode(XcodeRequest::Bind(_))));
        let previews = (editor.take_preview_requests().iter())
            .any(|asked| matches!(asked, PreviewRequest::Draw | PreviewRequest::Open));
        let sessions = (editor.take_session_requests().iter()).any(|asked| {
            matches!(
                asked,
                SessionRequest::Start { .. }
                    | SessionRequest::Worktree { .. }
                    | SessionRequest::WorktreeList
                    | SessionRequest::WorktreeRemove(None)
            )
        });
        git || review || flutter || xcode || previews || sessions
    }

    /// Runs each command in a file of a project, and compares what it does where that is trusted or not.
    #[test]
    fn the_commands_that_look_at_the_trust_are_those_that_wait() {
        let registry = registry();
        let mut looks = Vec::new();
        for (id, command) in registry.iter() {
            let mut any = false;
            for answer in [None, Some("1"), Some("a..b")] {
                for trusted in [false, true] {
                    let (mut editor, _) = in_project(trusted);
                    let invocation = Invocation {
                        answer,
                        ..Invocation::default()
                    };
                    let mut ctx = Ctx::invoked(&mut editor, invocation);
                    let said = registry.execute(id, &mut ctx, Args::NONE);
                    let refused = said.is_err_and(|why| why.to_string().contains("not trusted"));
                    any |= refused || host_looks_at_the_trust(&mut editor);
                }
            }
            if any {
                looks.push(command.name);
            }
        }
        let missing: Vec<_> = (looks.iter())
            .filter(|name| !needs_trust(name) && !NO_WAIT.contains(name))
            .collect();
        let needless: Vec<_> = NEEDS_TRUST
            .iter()
            .filter(|name| !looks.contains(name) && !SAYS_ELSE.contains(name))
            .collect();
        assert!(
            missing.is_empty() && needless.is_empty(),
            "missing {missing:?}, needless {needless:?}"
        );
    }

    #[test]
    fn one_waits_only_until_the_record_is_read() {
        let (mut editor, _) = in_project(true);
        assert!(!waits(&editor, "git-status"));
        editor.set_trust_record_unread(true);
        assert!(waits(&editor, "git-status"));
        assert!(!waits(&editor, "forward-char"), "it needs no trust");
    }
}
