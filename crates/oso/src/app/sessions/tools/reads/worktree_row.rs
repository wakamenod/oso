//! A row of `worktree_list`'s reply: a linked worktree as a listing job looked at it, with what
//! the UI thread holds of it, as JSON for an agent. Its leftovers (ADR 0275, section 3) are
//! counts and flags only: no ignored file's name goes over the agent channel.
//!
//! Must not depend on: the hosted table, key presses or how a frame is drawn.

use std::path::Path;

use serde_json::{Value, json};

use super::super::shown;
use crate::sessions::worktree::checks::{self, Held, Looked};

/// One row of a listing an agent waits for.
#[derive(Debug)]
pub(super) struct ListedRow {
    pub(super) looked: Looked,
    pub(super) held: Held,
    pub(super) sessions: Vec<String>,
    /// For a hosted session's listing, how many sessions outside its own space are in it: its
    /// `worktree_remove` asks the person (ADR 0221).
    pub(super) others: usize,
    /// For a hosted session's listing, how many of its sessions hold text in their input box:
    /// its `worktree_remove` asks the person too (ADR 0248).
    pub(super) drafted: usize,
}

/// Why `row`'s removal asks the person besides its branch, in words, if it does: the sessions
/// of other spaces in it, and its sessions with text in their input box, counted and never
/// quoted (ADR 0248).
fn others_in_it(row: &ListedRow) -> Option<String> {
    let others = match row.others {
        0 => None,
        1 => Some("1 session of another space is in it".to_owned()),
        n => Some(format!("{n} sessions of other spaces are in it")),
    };
    let drafted = match row.drafted {
        0 => None,
        1 => Some("1 session in it has text in its input box".to_owned()),
        n => Some(format!("{n} sessions in it have text in their input box")),
    };
    match (others, drafted) {
        (Some(others), Some(drafted)) => Some(format!("{others}, and {drafted}")),
        (others, drafted) => others.or(drafted),
    }
}

/// `row` as JSON; `cut` when the reply went before `gh` answered, `scoped` for an
/// orchestrator's listing, which names no session outside its space.
pub(super) fn worktree_row_json(row: &ListedRow, cut: bool, scoped: bool) -> Value {
    let looked = &row.looked;
    let path: &Path = &looked.listed.path;
    let (merged, landed, how) = match (&looked.merged, &looked.gh_pending) {
        (Some(m), _) => (Some(m.is_merged()), Some(m.is_landed()), m.how()),
        (None, Some(_)) if cut => (None, None, "unknown: gh was still asked".to_owned()),
        (None, _) => (None, None, "unknown".to_owned()),
    };
    let removable = checks::removable(looked, &row.held);
    let besides = others_in_it(row);
    let left = looked.leftovers.as_ref();
    json!({
        "path": shown(path),
        "branch": looked.listed.branch,
        "detached": looked.listed.detached,
        "uncommitted": looked.status.map(|status| status.changed),
        "untracked": looked.status.map(|status| status.untracked),
        "merged": merged,
        "landed": landed, // in a landing branch, not only an integration one (ADR 0275)
        "merged_how": how,
        // What is on this machine only (ADR 0275, section 3): counts and flags, no file names.
        "unpushed": left.and_then(|left| left.unpushed),
        "upstream": left.and_then(|left| left.upstream),
        "stashes": left.map(|left| left.stashes),
        "no_remote": left.map(|left| left.no_remote),
        "sessions": row.sessions,
        "other_sessions": looked.external,
        "unsaved_buffers": row.held.unsaved,
        "removable": removable == Ok(checks::Removal::Merged) && besides.is_none(),
        // Its branch is not merged, sessions of other spaces are in it, or text is in a
        // session's input box: worktree_remove asks the person (ADR 0220, 0221, 0248).
        "asks_person": matches!(removable, Ok(checks::Removal::Unmerged(_)))
            || (removable.is_ok() && besides.is_some()),
        // An orchestrator's listing names no session outside its space (Q7), and quotes no
        // draft.
        "kept_because": match (removable, besides) {
            (Ok(checks::Removal::Merged), None) => None,
            (Ok(checks::Removal::Merged), Some(besides)) => {
                Some(format!("{besides}: worktree_remove asks the person"))
            }
            (Ok(checks::Removal::Unmerged(unmerged)), None) => Some(format!(
                "its branch {}: worktree_remove asks the person",
                unmerged.words
            )),
            (Ok(checks::Removal::Unmerged(unmerged)), Some(besides)) => Some(format!(
                "its branch {}, and {besides}: worktree_remove asks the person",
                unmerged.words,
            )),
            (Err(checks::Check::Busy(_)), _) if scoped => {
                Some("a session in it is busy".to_owned())
            }
            (Err(checks::Check::Shell(_)), _) if scoped => {
                Some("a session in it still runs a background shell".to_owned())
            }
            (Err(check), _) => Some(check.why()),
        },
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use super::{ListedRow, worktree_row_json};
    use crate::git::ListedWorktree;
    use crate::sessions::worktree::checks::{Held, Looked};
    use crate::sessions::worktree::leftovers::Leftovers;
    use crate::sessions::worktree::porcelain::Status;

    fn row(leftovers: Option<Leftovers>, ignored: Vec<PathBuf>) -> ListedRow {
        ListedRow {
            looked: Looked {
                listed: ListedWorktree {
                    path: PathBuf::from("/r/.claude/worktrees/a"),
                    head: Some("a".repeat(40)),
                    branch: Some("a".to_owned()),
                    bare: false,
                    detached: false,
                    locked: false,
                    prunable: false,
                },
                linked: Ok(()),
                status: Some(Status::default()),
                merged: None,
                tip: None,
                ahead: None,
                ignored,
                leftovers,
                external: Vec::new(),
                registry_untold: None,
                busy: Vec::new(),
                shell: Vec::new(),
                gh_pending: None,
                removing: false,
                looked_at: Instant::now(),
            },
            held: Held::default(),
            sessions: Vec::new(),
            others: 0,
            drafted: 0,
        }
    }

    #[test]
    fn a_row_gives_its_leftovers_as_counts_and_no_ignored_name() {
        let left = Leftovers {
            unpushed: Some(2),
            upstream: Some(false),
            stashes: 1,
            no_remote: false,
        };
        let json = worktree_row_json(&row(Some(left), vec![PathBuf::from(".env")]), false, false);
        assert_eq!(json["unpushed"], 2);
        assert_eq!(json["upstream"], false);
        assert_eq!(json["stashes"], 1);
        assert_eq!(json["no_remote"], false);
        assert!(!json.to_string().contains(".env"), "{json}");
        // Not read: every field is null.
        let json = worktree_row_json(&row(None, Vec::new()), false, false);
        for key in ["unpushed", "upstream", "stashes", "no_remote"] {
            assert!(json[key].is_null(), "{key}: {json}");
        }
    }
}
