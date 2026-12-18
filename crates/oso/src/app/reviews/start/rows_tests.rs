//! A start's rows (ADR 0322): the space's pull requests and worktrees, labelled with their
//! repositories, what a typed answer names, and where a typed number goes.
//!
//! Must not depend on: the app, threads, git or files; these work on rows made here.

use std::path::{Path, PathBuf};

use super::{
    Named, PullRow, WorktreeRow, default_repository, named_pull, pull_rows, worktree_rows,
    worktrees_of,
};
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{PullState, SpacePull};

fn members() -> Vec<(String, PathBuf)> {
    vec![
        ("front".into(), PathBuf::from("/w/front")),
        ("back".into(), PathBuf::from("/w/back")),
    ]
}

/// Pull request `number` of the repository at `root`, made at `created` seconds and ended at
/// `ended`, as the record keeps it.
fn pull(
    root: &str,
    number: u64,
    state: PullState,
    (created, ended): (u64, Option<u64>),
) -> SpacePull {
    SpacePull {
        space: SpaceId::from_random([1; 16]),
        repo: "github.com/o/r".to_owned(),
        root: PathBuf::from(root),
        number,
        branch: format!("b{number}"),
        title: format!("Title {number}"),
        state,
        created: Some(created),
        ended,
        worktree: PathBuf::from(format!("{root}/.wt/b{number}")),
        sessions: Vec::new(),
        read: 0,
        base: None,
        head: None,
        merge: None,
        landed: None,
        judged: None,
        by_hand: false,
    }
}

#[test]
fn p_lists_the_space_s_pull_requests_of_its_repositories_open_first_newest_first_labelled() {
    let pulls = [
        pull("/w/front", 3, PullState::Merged, (10, Some(50))),
        pull("/w/back", 4, PullState::Open, (20, None)),
        pull("/w/front", 5, PullState::Open, (30, None)),
        pull("/w/back", 6, PullState::Closed, (40, Some(45))),
        // Of a repository that is not one of them, as one no longer trusted.
        pull("/w/other", 7, PullState::Open, (60, None)),
        // The same one twice keeps its first.
        pull("/w/front", 5, PullState::Open, (30, None)),
    ];
    let rows = pull_rows(&pulls, &members());
    let texts: Vec<&str> = rows.iter().map(|row| row.text.as_str()).collect();
    assert_eq!(texts, ["front #5", "back #4", "front #3", "back #6"]);
    assert_eq!(
        rows[0],
        PullRow {
            text: "front #5".into(),
            annotation: "open \u{b7} b5 \u{b7} Title 5".into(),
            member: 0,
            number: 5,
        }
    );
    assert_eq!(rows[2].annotation, "merged \u{b7} b3 \u{b7} Title 3");
    assert_eq!(rows[3].member, 1);
}

#[test]
fn a_row_s_branch_and_title_are_escaped() {
    let mut odd = pull("/w/front", 8, PullState::Open, (1, None));
    odd.title = "x\n\u{1b}[2J\u{202e}y".into();
    odd.branch = "f\u{202e}\n".into();
    let rows = pull_rows([&odd], &members());
    assert!(
        !rows[0].annotation.contains(['\n', '\u{1b}', '\u{202e}']),
        "{:?}",
        rows[0].annotation
    );
}

#[test]
fn a_typed_answer_names_a_row_a_number_of_the_default_or_a_repository_s_number() {
    let rows = pull_rows(
        &[pull("/w/back", 4, PullState::Open, (1, None))],
        &members(),
    );
    let names = ["front".to_owned(), "back".to_owned()];
    let named = |text: &str, default| named_pull(text, &rows, &names, default);
    let pull_of = |member, number| Named::Pull { member, number };
    assert_eq!(named(" back #4 ", None), pull_of(1, 4));
    assert_eq!(named("12", Some(0)), pull_of(0, 12));
    assert_eq!(named("#12", Some(1)), pull_of(1, 12));
    assert_eq!(named("12", None), Named::NoRepository(12));
    assert_eq!(named("front #9", None), pull_of(0, 9));
    assert_eq!(named("front#9", None), pull_of(0, 9));
    assert_eq!(named("elsewhere #9", Some(0)), Named::Nothing);
    assert_eq!(named("front #0", Some(0)), Named::Nothing);
    assert_eq!(named("seven", Some(0)), Named::Nothing);
}

#[test]
fn w_lists_every_repository_s_worktrees_once_labelled_by_its_repository() {
    let worktrees = |root: &Path| match root.to_str() {
        Some("/w/front") => vec![PathBuf::from("/w/front"), PathBuf::from("/w/front-a")],
        Some("/w/back") => vec![
            PathBuf::from("/w/back"),
            PathBuf::from("/w/front-a"),
            PathBuf::from("/w/back\nb"),
        ],
        _ => Vec::new(),
    };
    let plain = |text: &str| !text.contains('\n');
    let rows = worktree_rows(&members(), worktrees, plain);
    let row = |path: &str, member| WorktreeRow {
        path: PathBuf::from(path),
        member,
    };
    assert_eq!(
        rows,
        [row("/w/front", 0), row("/w/front-a", 0), row("/w/back", 1)]
    );
}

#[test]
fn a_typed_number_goes_to_the_selected_buffer_s_repository_else_the_one_in_use_else_the_only() {
    let none = |_: &Path| None;
    let trusted = members();
    let pick = |selected: Option<&str>, used: Option<&str>| {
        default_repository(
            &trusted,
            selected.map(Path::new),
            used.map(Path::new),
            |path: &Path| (path == Path::new("/w/back-wt")).then(|| PathBuf::from("/w/back")),
        )
    };
    assert_eq!(pick(Some("/w/back"), Some("/w/front")), Some(1));
    assert_eq!(pick(Some("/w/back-wt"), None), Some(1));
    assert_eq!(pick(Some("/elsewhere"), Some("/w/front")), Some(0));
    assert_eq!(pick(None, None), None);
    assert_eq!(
        default_repository(&trusted, None, Some(Path::new("/gone")), none),
        None
    );
    let one = &trusted[..1];
    assert_eq!(default_repository(one, None, None, none), Some(0));
}

#[test]
fn the_worktrees_listed_are_the_main_checkout_then_each_other_once() {
    let root = Path::new("/w/front");
    let listed = [PathBuf::from("/w/front"), PathBuf::from("/w/front-a")];
    let held = [PathBuf::from("/w/front-a"), PathBuf::from("/w/front/.wt/b")];
    assert_eq!(
        worktrees_of(root, &listed, &held),
        [
            PathBuf::from("/w/front"),
            PathBuf::from("/w/front-a"),
            PathBuf::from("/w/front/.wt/b"),
        ]
    );
    assert_eq!(worktrees_of(root, &[], &[]), [PathBuf::from("/w/front")]);
}
