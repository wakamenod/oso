//! The review glue's choices that need no window: which scope a request names, what a review
//! is called, which open review a request finds, what reopening one does, which reports are
//! dropped, and what a project no longer trusted stops.
//!
//! Must not depend on: winit, the renderer or the review's threads.

use std::collections::VecDeque;
use std::path::PathBuf;

use oso_core::editor::{Editor, ReviewId, ScopeKind};
use oso_core::project::ProjectId;

use super::scope::same_scope;
use super::state::{Baseliner, Reopen, Reviews, Running};
use super::{fetching_said, found_said, scope_label, scope_of};
use crate::commands::review::{MAX_NAME, one_line};
use crate::git::Id;
use crate::git::TrustedRoot;
use crate::review::Reviewer;
use crate::review::Scope;
use crate::review::view::{self, View};

fn id(digit: u8) -> Id {
    Id::parse(&[digit; 40]).unwrap()
}

#[test]
fn a_request_names_its_scope_or_says_why_it_cannot() {
    assert_eq!(
        scope_of(ScopeKind::Uncommitted, None, None),
        Ok(Scope::Uncommitted)
    );
    assert_eq!(
        scope_of(ScopeKind::Session, None, None),
        Err("No baseline: B takes one")
    );
    assert_eq!(
        scope_of(ScopeKind::Session, None, Some(id(b'1'))),
        Ok(Scope::Session { baseline: id(b'1') })
    );
    assert_eq!(
        scope_of(ScopeKind::Branch, Some("main".into()), None),
        Ok(Scope::Branch {
            base: "main".into()
        })
    );
    assert_eq!(
        scope_of(ScopeKind::Range, Some("a..b".into()), None),
        Ok(Scope::Range {
            from: "a".into(),
            to: "b".into()
        })
    );
    assert_eq!(
        scope_of(ScopeKind::Range, Some("a".into()), None),
        Err("A range is FROM..TO")
    );
    assert_eq!(
        scope_of(ScopeKind::Commit, None, None),
        Err("No revision was named")
    );
    assert!(scope_of(ScopeKind::PullRequest, None, None).is_err());
    assert_eq!(
        scope_of(ScopeKind::PullRequest, Some("12".into()), None),
        Ok(Scope::PullRequest { number: 12 })
    );
    for bad in ["", "0", "+1", "-1", "1a", " 1", "١", "1234567890123456789"] {
        assert!(
            scope_of(ScopeKind::PullRequest, Some(bad.into()), None).is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn a_session_review_is_the_same_whatever_its_baseline_and_others_by_their_revision() {
    let first = Scope::Session { baseline: id(b'1') };
    let second = Scope::Session { baseline: id(b'2') };
    assert!(same_scope(&first, &second));
    assert!(same_scope(&Scope::Staged, &Scope::Staged));
    assert!(!same_scope(&Scope::Staged, &Scope::Unstaged));
    let main = Scope::Branch {
        base: "main".into(),
    };
    let dev = Scope::Branch { base: "dev".into() };
    assert!(!same_scope(&main, &dev));
}

#[test]
fn names_are_one_line_with_no_control_and_cut() {
    assert_eq!(one_line("a\nb\x1b[0m\r", 10), "a b [0m ");
    let long = "x".repeat(MAX_NAME + 5);
    let cut = scope_label(&Scope::Commit {
        revision: long.clone(),
    });
    assert_eq!(cut.chars().count(), MAX_NAME + 1);
    assert!(cut.ends_with('\u{2026}'));
    assert_eq!(
        scope_label(&Scope::Range {
            from: "a".into(),
            to: "b".into()
        }),
        "range a..b"
    );
}

/// A root no one reviews in: the threads below never run git, as they are asked nothing.
fn root() -> TrustedRoot {
    TrustedRoot::for_tests(PathBuf::from("/nowhere/oso-review-glue"))
}

fn reviewer(root: &TrustedRoot) -> Reviewer {
    Reviewer::start(root.clone(), None, |_| true).unwrap()
}

/// An open review of `project`, its thread's `serial`th start.
fn running(id: ReviewId, project: ProjectId, scope: Scope, serial: u64) -> Running {
    let root = root();
    Running {
        id,
        project,
        scope,
        reviewer: Some(reviewer(&root)),
        root,
        serial,
        view: View::start("t".into(), |_| true).unwrap(),
        texts: VecDeque::new(),
        revoked: false,
        carrying: VecDeque::new(),
        layout: super::layout::Layout::default(),
        refresher: super::watch::Refresher::default(),
        read_once: false,
        shows_read: false,
        decisions: super::decide::Decisions::default(),
        folded: false,
        shown_folded: false,
        saving: super::keep::Saving::default(),
        files: super::files::Told::default(),
        pr: None,
        jumping: None,
        sides: Vec::new(),
        held: std::sync::Arc::default(),
        walk: None,
        pull: None,
        pull_wanted: None,
        checkpoint: None,
        checkpoint_moves: 0,
    }
}

/// An editor with a review open in a project, and the two.
fn editor_with_review() -> (Editor, ProjectId, ReviewId) {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let (id, _) = editor.add_review(project, "*review*".into());
    (editor, project, id)
}

#[test]
fn a_report_of_a_thread_started_over_or_of_a_closed_review_is_dropped() {
    let (_editor, project, id) = editor_with_review();
    let mut reviews = Reviews::default();
    reviews.open.push(running(id, project, Scope::Staged, 3));
    assert_eq!(reviews.current(id, 3), Some(0));
    assert_eq!(reviews.current(id, 2), None);
    // Closing it hands back the text it left waiting, for the app to free.
    reviews.open[0]
        .texts
        .push_back(Box::new(view::built("t", Vec::new())));
    let closed = reviews.close(id).unwrap();
    assert_eq!(closed.texts.len(), 1);
    assert_eq!(reviews.current(id, 3), None);
    assert!(reviews.close(id).is_none());
}

#[test]
fn reopening_refreshes_opens_a_new_baseline_or_starts_a_revoked_review_over() {
    let (_editor, project, review) = editor_with_review();
    let one = Scope::Session { baseline: id(b'1') };
    let two = Scope::Session { baseline: id(b'2') };
    let mut open = running(review, project, one.clone(), 1);
    assert_eq!(open.reopen(&one), Reopen::Refresh);
    assert_eq!(open.reopen(&two), Reopen::Open);
    open.revoked = true;
    assert_eq!(open.reopen(&one), Reopen::Restart);
    assert_eq!(open.reopen(&two), Reopen::Restart);
}

#[test]
fn only_the_latest_baseline_thread_of_a_project_reports() {
    let (_editor, project, _) = editor_with_review();
    let mut reviews = Reviews::default();
    for serial in [1, 2] {
        let root = root();
        reviews.add_baseliner(Baseliner {
            project,
            serial,
            _reviewer: reviewer(&root),
            root,
        });
    }
    assert_eq!(reviews.baseliners.len(), 1);
    assert!(
        !reviews.take_baseliner(project, 1),
        "replaced by the second B"
    );
    assert!(reviews.take_baseliner(project, 2));
    assert!(!reviews.take_baseliner(project, 2), "done once");
}

#[test]
fn a_project_no_longer_trusted_stops_its_reviews_baselines_and_counts() {
    let (_editor, project, id) = editor_with_review();
    let mut reviews = Reviews::default();
    reviews
        .open
        .push(running(id, project, Scope::Uncommitted, 1));
    let baseline_root = root();
    reviews.add_baseliner(Baseliner {
        project,
        serial: 2,
        _reviewer: reviewer(&baseline_root),
        root: baseline_root.clone(),
    });
    let counts_root = root();
    reviews.counted = Some((project, counts_root.clone()));
    reviews.base_wanted = Some(project);

    reviews.revoke_untrusted(|_| true);
    assert!(!reviews.open[0].revoked);
    assert_eq!(reviews.baseliners.len(), 1);
    assert!(reviews.counted.is_some());

    reviews.revoke_untrusted(|_| false);
    assert!(reviews.open[0].revoked);
    assert!(reviews.open[0].root.revoked());
    assert!(reviews.baseliners.is_empty());
    assert!(baseline_root.revoked());
    // Its report, should one come, is not used.
    assert!(!reviews.take_baseliner(project, 2));
    assert!(reviews.counted.is_none());
    assert!(counts_root.revoked());
    assert_eq!(reviews.base_wanted, None);
}

#[test]
fn what_is_said_of_a_pull_request_puts_its_escaped_title_last() {
    let found = |title: &str, branch: &str, head_checked_out: bool| crate::review::pr::PrFound {
        number: 7,
        title: title.into(),
        head_branch: branch.into(),
        worktree: None,
        head_checked_out,
        by_commit: false,
        head: crate::git::Id::parse(&[b'a'; 40]).unwrap(),
        tied: None,
    };
    assert_eq!(
        found_said(&found("Add b", "feature", false), None),
        "Reviewing #7, its head commit shows \u{b7} feature \u{b7} Add b"
    );
    assert_eq!(
        found_said(&found("Add b", "feature", true), None),
        "Reviewing #7, checked out here, so the work tree shows \u{b7} feature \u{b7} Add b"
    );
    // A title or branch holding a line break, an escape or a reordering mark says none.
    let said = found_said(&found("x\n\u{1b}[2J\u{202e}y", "f\u{202e}\n", false), None);
    assert!(!said.contains(['\n', '\u{1b}', '\u{202e}']), "{said:?}");
    assert!(
        said.starts_with("Reviewing #7, its head commit shows \u{b7} "),
        "{said:?}"
    );
    // A branch that spells oso's words comes after them.
    let spelled = "a,\u{3000}checked\u{3000}out\u{3000}here";
    let said = found_said(&found("t", spelled, false), None);
    assert!(
        said.starts_with("Reviewing #7, its head commit shows \u{b7} "),
        "{said:?}"
    );
    // Why its head is not checked out where it opened, in oso's words, before the branch; not
    // once it is checked out there.
    let why = Some(super::head::NOWHERE);
    assert_eq!(
        found_said(&found("Add b", "feature", false), why),
        "Reviewing #7, its head commit shows, as its head is checked out in no worktree here \u{b7} feature \u{b7} Add b"
    );
    assert!(
        found_said(&found("Add b", "feature", true), why)
            .starts_with("Reviewing #7, checked out here, so the work tree shows \u{b7} ")
    );
    // Told by its commit alone, it says so.
    let by_commit = crate::review::pr::PrFound {
        by_commit: true,
        ..found("Add b", "feature", true)
    };
    assert_eq!(
        found_said(&by_commit, None),
        "Reviewing #7, checked out here by its commit alone, so the work tree shows \u{b7} feature \u{b7} Add b"
    );
    // Checked out elsewhere, as where a saved review reopens on the main checkout: which worktree,
    // by its directory's name, escaped, and the key that opens the review there; a reason it has
    // already comes first.
    let elsewhere = |tree: &str| crate::review::pr::PrFound {
        worktree: Some(tree.into()),
        ..found("Add b", "feature", false)
    };
    assert_eq!(
        found_said(&elsewhere("/trees/fix-tree"), None),
        "Reviewing #7, its head commit shows; p in the review menu opens it in fix-tree \u{b7} feature \u{b7} Add b"
    );
    let said = found_said(&elsewhere("/trees/x\n\u{1b}[2J\u{202e}y"), None);
    assert!(!said.contains(['\n', '\u{1b}', '\u{202e}']), "{said:?}");
    assert_eq!(
        found_said(
            &elsewhere("/trees/fix-tree"),
            Some(super::head::NOT_TRUSTED)
        ),
        "Reviewing #7, its head commit shows, as its worktree is not trusted \u{b7} feature \u{b7} Add b"
    );
    let said = fetching_said(7, "up\u{1b}[31mstream");
    assert!(!said.contains('\u{1b}'), "{said:?}");
}
