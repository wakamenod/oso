//! `worktree_remove`'s question (ADR 0220): an agent's removal of a worktree whose branch is
//! not merged asks the person each time, whatever their configuration lets agents do without
//! asking. Only the person's `y` removes it; the branch is kept.
//!
//! Must not depend on: `app`, `dispatch` or the UI thread; these are words over plain text.

use super::quoted;

/// What `?` shows of a removal that asks, after the question.
pub const REMOVE_DETAILS: &str = "oso stops the idle sessions in the worktree, as k in *Spaces* \
     does, and runs git worktree remove, never --force; the sessions that were in it are \
     archived, and A under Archived in *Spaces* brings one back. The branch and its commits are \
     kept, and no other check is skipped: uncommitted files, unsaved buffers and busy sessions \
     still keep the worktree.";

/// The question of session `caller`'s removal of the worktree at `place`, whose branch is not
/// merged as `unmerged` says (`checks::Unmerged::said`).
pub fn remove_question(caller: &str, place: &str, unmerged: &str) -> String {
    format!(
        "let session {} remove worktree {}, keeping its branch? {unmerged}.",
        quoted(caller),
        quoted(place)
    )
}

#[cfg(test)]
mod tests {
    use super::remove_question;

    #[test]
    fn the_question_quotes_what_an_agent_chose() {
        let asked = remove_question(
            "orch\"estrator",
            "/r/.claude/worktrees/a",
            "Branch \"a\" has 2 commits not merged into origin/main",
        );
        assert_eq!(
            asked,
            "let session \"orch\\\"estrator\" remove worktree \"/r/.claude/worktrees/a\", keeping \
             its branch? Branch \"a\" has 2 commits not merged into origin/main."
        );
    }
}
