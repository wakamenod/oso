//! A row of `worktree_list`'s reply: a linked worktree as a listing job looked at it, with what
//! the UI thread holds of it, as JSON for an agent. Its leftovers (ADR 0275, section 3) are
//! counts and flags only: no ignored file's name goes over the agent channel.
//!
//! Must not depend on: the hosted table, key presses or how a frame is drawn.

use std::path::Path;

use serde_json::{Value, json};

use super::super::shown;
use crate::sessions::worktree::checks::{self, Held, Looked};
use crate::sessions::worktree::merged::Merged;

/// One row of a listing an agent waits for.
#[derive(Debug)]
pub(super) struct ListedRow {
    pub(super) looked: Looked,
    pub(super) held: Held,
    pub(super) sessions: Vec<String>,
    /// For a hosted session's listing, how many sessions outside its own space are in it: its
    /// `worktree_remove` asks the person (ADR 0221).
    pub(super) others: usize,
    /// The caller is in no space: every other session is one of those (ADR 0221).
    pub(super) in_none: bool,
    /// For a hosted session's listing, how many of its sessions hold text in their input box:
    /// its `worktree_remove` asks the person too (ADR 0248).
    pub(super) drafted: usize,
    /// Whether the person's setting lets the caller remove it with no question, landed or not,
    /// saving its uncommitted and untracked files first (ADR 0331).
    pub(super) saves: bool,
}

/// Why `row`'s removal asks the person besides its branch, in words, if it does: the sessions
/// of other spaces in it, and its sessions with text in their input box, counted and never
/// quoted (ADR 0248).
fn others_in_it(row: &ListedRow) -> Option<String> {
    let others = match row.others {
        0 => None,
        1 if row.in_none => Some("1 other session is in it".to_owned()),
        n if row.in_none => Some(format!("{n} other sessions are in it")),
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

/// `looked`'s merge forecast as JSON, `null` when it was not forecast or its branch is merged.
fn forecast_json(looked: &Looked) -> Value {
    let (Some(forecast), Some(Merged::No(_))) = (&looked.forecast, &looked.merged) else {
        return Value::Null;
    };
    match &forecast.result {
        Ok(conflicts) => json!({
            "into": forecast.into,
            "conflicts": conflicts.count,
            "files": conflicts.files,
        }),
        Err(why) => json!({ "into": forecast.into, "unknown": why }),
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
    let depth = if row.saves {
        checks::Depth::Saving
    } else {
        checks::Depth::UntilRefused
    };
    let removable = checks::removable_at(looked, &row.held, depth);
    let besides = others_in_it(row);
    // What worktree_remove takes with no question: a landed branch, or any for a caller the
    // person's setting lets remove it unasked (ADR 0331).
    let unasked = match &removable {
        Ok(checks::Removal::Merged) => true,
        Ok(checks::Removal::Unmerged(_)) => row.saves,
        Err(_) => false,
    };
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
        // Whether its branch, not merged, would merge into its landing branch cleanly (ADR
        // 0287): conflicted tracked files' names, never what git ignores.
        "merge_forecast": forecast_json(looked),
        "sessions": row.sessions,
        "other_sessions": looked.external,
        "unsaved_buffers": row.held.unsaved,
        "removable": unasked && besides.is_none(),
        // Its branch is not merged, sessions of other spaces are in it, or text is in a
        // session's input box: worktree_remove asks the person (ADR 0220, 0221, 0248), but
        // not of a branch for a caller the setting lets remove it unasked (ADR 0331).
        "asks_person": removable.is_ok() && (!unasked || besides.is_some()),
        // An orchestrator's listing names no session outside its space (Q7), and quotes no
        // draft.
        "kept_because": match (removable, besides) {
            (Ok(checks::Removal::Merged), None) => None,
            (Ok(checks::Removal::Merged), Some(besides)) => {
                Some(format!("{besides}: worktree_remove asks the person"))
            }
            (Ok(checks::Removal::Unmerged(_)), None) if row.saves => None,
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
                forecast: None,
                looked_at: Instant::now(),
            },
            held: Held::default(),
            sessions: Vec::new(),
            others: 0,
            in_none: false,
            drafted: 0,
            saves: false,
        }
    }

    #[test]
    fn a_caller_in_no_space_hears_of_other_sessions_not_of_other_spaces() {
        let says = |others, in_none| {
            let row = ListedRow {
                others,
                in_none,
                ..row(None, Vec::new())
            };
            super::others_in_it(&row)
        };
        assert_eq!(says(0, true), None);
        assert_eq!(says(1, true).unwrap(), "1 other session is in it");
        assert_eq!(says(2, true).unwrap(), "2 other sessions are in it");
        assert_eq!(
            says(1, false).unwrap(),
            "1 session of another space is in it"
        );
    }

    #[test]
    fn a_row_the_caller_removes_unasked_asks_no_one_unless_another_space_or_a_draft_is_in_it() {
        use crate::sessions::worktree::merged::Merged;
        let mut open = row(None, Vec::new());
        open.looked.merged = Some(Merged::No("not merged".into()));
        open.looked.tip = Some("b".repeat(40));
        open.looked.status = Some(Status {
            changed: 1,
            untracked: 2,
        });
        // Without the setting: uncommitted files refuse it, as before.
        let json = worktree_row_json(&open, false, true);
        assert_eq!(json["removable"], false, "{json}");
        assert_eq!(json["asks_person"], false, "{json}");
        assert!(json["kept_because"].is_string(), "{json}");
        // With it, for this caller (ADR 0331): it goes with no question, saving a patch.
        open.saves = true;
        let json = worktree_row_json(&open, false, true);
        assert_eq!(json["removable"], true, "{json}");
        assert_eq!(json["asks_person"], false, "{json}");
        assert!(json["kept_because"].is_null(), "{json}");
        // A session of another space in it, or a draft, still asks the person.
        open.others = 1;
        let json = worktree_row_json(&open, false, true);
        assert_eq!(json["removable"], false, "{json}");
        assert_eq!(json["asks_person"], true, "{json}");
        open.others = 0;
        // An unsaved buffer still refuses.
        open.looked.status = Some(Status::default());
        open.held.unsaved = 1;
        let json = worktree_row_json(&open, false, true);
        assert_eq!(json["removable"], false, "{json}");
        assert_eq!(json["asks_person"], false, "{json}");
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
        assert!(json["merge_forecast"].is_null(), "{json}");
        // Not read: every field is null.
        let json = worktree_row_json(&row(None, Vec::new()), false, false);
        for key in ["unpushed", "upstream", "stashes", "no_remote"] {
            assert!(json[key].is_null(), "{key}: {json}");
        }
    }

    #[test]
    fn a_branch_not_merged_gives_its_forecast_and_a_merged_one_null() {
        use crate::sessions::worktree::forecast::{Conflicts, Forecast};
        use crate::sessions::worktree::merged::Merged;
        let mut open = row(None, Vec::new());
        open.looked.merged = Some(Merged::No("not merged".into()));
        open.looked.forecast = Some(Forecast {
            into: Some("origin/main".into()),
            result: Ok(Conflicts {
                count: 1,
                files: vec!["a.rs".into()],
            }),
        });
        let json = worktree_row_json(&open, false, false);
        assert_eq!(
            json["merge_forecast"],
            serde_json::json!({ "into": "origin/main", "conflicts": 1, "files": ["a.rs"] })
        );
        open.looked.forecast = Some(Forecast {
            into: None,
            result: Err("no landing branch".into()),
        });
        let json = worktree_row_json(&open, false, false);
        assert_eq!(json["merge_forecast"]["unknown"], "no landing branch");
        assert!(json["merge_forecast"]["into"].is_null());
        open.looked.merged = Some(Merged::Ancestor("origin/main".into()));
        assert!(worktree_row_json(&open, false, false)["merge_forecast"].is_null());
    }
}
