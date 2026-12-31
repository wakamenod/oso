//! The plan of a space's finish: which worktrees it removes and why it keeps the others, and
//! what its text and its question say.
//!
//! Must not depend on: git, the app or a window.

use std::path::PathBuf;

use super::{Plan, Row, Running, Sessions, Verdict, judge, row};
use crate::git::ListedWorktree;
use crate::sessions::worktree::checks::{Held, Looked};
use crate::sessions::worktree::leftovers::Leftovers;
use crate::sessions::worktree::merged::Merged;
use crate::sessions::worktree::porcelain::Status;

/// A clean linked worktree whose branch landed in `origin/main`, with nothing else in it.
fn landed() -> Looked {
    Looked {
        listed: ListedWorktree {
            path: PathBuf::from("/r/.claude/worktrees/a"),
            head: None,
            branch: Some("a".to_owned()),
            bare: false,
            detached: false,
            locked: false,
            prunable: false,
        },
        linked: Ok(()),
        status: Some(Status::default()),
        merged: Some(Merged::Ancestor("origin/main".to_owned())),
        tip: Some("abc".to_owned()),
        ahead: None,
        ignored: Vec::new(),
        leftovers: Some(Leftovers::default()),
        external: Vec::new(),
        registry_untold: None,
        busy: Vec::new(),
        shell: Vec::new(),
        gh_pending: None,
        removing: false,
        forecast: None,
        looked_at: std::time::Instant::now(),
    }
}

fn kept(verdict: &Verdict) -> (&str, bool) {
    match verdict {
        Verdict::Kept { why, markable } => (why, *markable),
        Verdict::Remove => panic!("removed"),
    }
}

#[test]
fn a_landed_clean_worktree_is_removed_and_what_only_this_machine_holds_keeps_one() {
    let held = Held::default();
    assert_eq!(judge(&landed(), &held, &[], &[]), Verdict::Remove);
    let mut unpushed = landed();
    unpushed.leftovers = Some(Leftovers {
        unpushed: Some(2),
        ..Leftovers::default()
    });
    assert_eq!(
        kept(&judge(&unpushed, &held, &[], &[])),
        ("2 commits on no remote", true)
    );
    let mut not_landed = landed();
    not_landed.merged = Some(Merged::No("not merged into origin/main".to_owned()));
    let verdict = judge(&not_landed, &held, &[], &[]);
    let (why, markable) = kept(&verdict);
    assert!(why.starts_with("not landed: "), "{why}");
    assert!(markable);
}

#[test]
fn a_draft_unsaved_buffer_or_changes_keep_a_worktree_and_cannot_be_marked() {
    let looked = landed();
    let drafted = judge(&looked, &Held::default(), &["docs".to_owned()], &[]);
    assert_eq!(kept(&drafted), ("draft in session \"docs\"", false));
    let unsaved = Held {
        unsaved: 1,
        ..Held::default()
    };
    assert!(!kept(&judge(&looked, &unsaved, &[], &[])).1);
    let mut dirty = landed();
    dirty.status = Some(Status {
        changed: 1,
        untracked: 0,
    });
    assert!(!kept(&judge(&dirty, &Held::default(), &[], &[])).1);
}

#[test]
fn a_busy_session_the_finish_stops_keeps_no_worktree_but_a_shell_does() {
    let mut looked = landed();
    looked.busy = vec!["api".to_owned()];
    let held = Held {
        busy: vec!["api (screen not read)".to_owned()],
        ..Held::default()
    };
    assert_eq!(
        judge(&looked, &held, &[], &["api".to_owned()]),
        Verdict::Remove
    );
    assert!(kept(&judge(&looked, &held, &[], &[])).0.contains("busy"));
    let mut shell = landed();
    shell.shell = vec!["api".to_owned()];
    assert!(
        kept(&judge(&shell, &Held::default(), &[], &["api".to_owned()]))
            .0
            .contains("shell")
    );
}

#[test]
fn the_plan_and_its_question_name_what_is_removed_stopped_and_kept() {
    let mut looked = landed();
    looked.ignored = vec![PathBuf::from(".env")];
    let mut plan = Plan {
        name: "login".to_owned(),
        rows: vec![
            row(&looked, &Held::default(), &[], &[]),
            Row {
                verdict: Verdict::Kept {
                    why: "1 commit on no remote".to_owned(),
                    markable: true,
                },
                ..row(&landed(), &Held::default(), &[], &[])
            },
        ],
        sessions: Sessions {
            archived: vec!["orch".to_owned(), "api".to_owned()],
            stopped: 1,
            idle: 0,
            busy: vec![Running {
                name: "api".to_owned(),
                state: "working".to_owned(),
                kept: None,
            }],
            kept: Vec::new(),
            buffers: 2,
            kept_buffers: Vec::new(),
        },
    };
    let text = plan.text();
    assert!(text.contains("  x  /r/.claude/worktrees/a  a  merged (in origin/main)\n       deletes what git ignores: .env\n"), "{text}");
    assert!(
        text.contains("  -  /r/.claude/worktrees/a  a  kept: 1 commit on no remote;  m marks it\n"),
        "{text}"
    );
    assert!(
        text.contains("  x  orch, api  1 stopped, 1 busy (stopped first): api (working)\n"),
        "{text}"
    );
    assert!(text.contains("Then the space is closed.\n"), "{text}");
    assert_eq!(
        plan.question(),
        "Finish space \"login\": stop busy sessions \"api\" (working), remove 1 worktree, \
         archive 2 sessions, close 2 buffers, close the space?"
    );
    plan.sessions.busy.clear();
    plan.sessions.kept = vec![Running {
        name: "docs".to_owned(),
        state: "working".to_owned(),
        kept: Some("holds a draft".to_owned()),
    }];
    assert!(
        plan.text()
            .contains("  -  docs  kept running: working, holds a draft\n")
    );
    assert!(plan.text().contains("Then the space stays open"));
    assert!(
        plan.question().ends_with(
            "and keep the space open, as \"docs\" (working, holds a draft) keeps running?"
        ),
        "{}",
        plan.question()
    );
}

#[test]
fn a_removed_worktrees_row_names_the_sessions_in_it_that_are_not_of_the_space() {
    let mut own = row(&landed(), &Held::default(), &[], &[]);
    own.others = vec!["notes (no space)".to_owned(), "api (space docs)".to_owned()];
    let mut plan = Plan {
        name: "login".to_owned(),
        rows: vec![own],
        sessions: Sessions::default(),
    };
    let line = "       stops and archives, not of this space: notes (no space), api (space docs)\n";
    assert!(plan.text().contains(line), "{}", plan.text());
    // Its second line is the row's too.
    assert_eq!(plan.row_at(4), Some(0));
    plan.rows[0].mark();
    assert!(
        !plan.text().contains("not of this space"),
        "kept, it ends none"
    );
}

#[test]
fn m_removes_a_markable_kept_row_and_keeps_a_row_marked_x_but_no_other() {
    let mut landed = row(&landed(), &Held::default(), &[], &[]);
    assert!(landed.removes() && landed.mark() && !landed.removes());
    assert_eq!(landed.marked, Some(false));
    assert!(landed.mark() && landed.removes());
    assert_eq!(landed.marked, None, "back as it was");
    let mut unpushed = Row {
        verdict: Verdict::Kept {
            why: "1 commit on no remote".to_owned(),
            markable: true,
        },
        ..landed.clone()
    };
    assert!(unpushed.mark() && unpushed.removes());
    let mut drafted = Row {
        verdict: Verdict::Kept {
            why: "draft".to_owned(),
            markable: false,
        },
        ..landed.clone()
    };
    assert!(!drafted.mark() && !drafted.removes());

    let mut looked = landed_with_ignored();
    looked.listed.path = PathBuf::from("/r/b");
    let plan = Plan {
        name: "s".to_owned(),
        rows: vec![
            landed.clone(),
            row(&looked, &Held::default(), &[], &[]),
            unpushed.clone(),
        ],
        sessions: Sessions::default(),
    };
    // The heading, a blank line and "Worktrees" come first; the second row has a second line.
    assert_eq!(plan.row_at(2), None);
    assert_eq!(plan.row_at(3), Some(0));
    assert_eq!(plan.row_at(4), Some(1));
    assert_eq!(plan.row_at(5), Some(1));
    assert_eq!(plan.row_at(6), Some(2));
    assert_eq!(plan.row_at(7), None);
    let text = plan.text();
    assert_eq!(
        text.lines().nth(6),
        Some("  x  /r/.claude/worktrees/a  a  marked by you: 1 commit on no remote")
    );
    assert!(
        plan.question()
            .contains("remove 3 worktrees (1 marked by you)"),
        "{}",
        plan.question()
    );
    unpushed.mark();
    let plan = Plan {
        rows: vec![unpushed],
        ..plan
    };
    assert!(
        plan.text()
            .contains("kept: 1 commit on no remote;  m marks it")
    );
}

fn landed_with_ignored() -> Looked {
    let mut looked = landed();
    looked.ignored = vec![PathBuf::from(".env")];
    looked
}
