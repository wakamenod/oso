//! Tests of what the tree calls each session, as the session switches list it (ADR 0136, as
//! amended): its title under the worktree it is named after, its name elsewhere, and its tag in
//! its space's own directory, whatever the list is grouped by; and its repository where its
//! space has two or more (ADR 0332).
//!
//! Must not depend on: `app` or `dispatch`; plain data in, names out.

use std::path::PathBuf;

use super::super::{Entry, Key, List, Project, Worktree};
use super::tests::{session, tree};
use crate::sessions::state::State;

#[test]
fn the_tree_calls_a_session_as_its_row_does_whatever_the_list_is_grouped_by() {
    let mut tree = tree();
    let space = tree.spaces[0].id.clone();
    tree.spaces[0].directory = Some(PathBuf::from("/s/oso-2"));
    tree.spaces[0].orchestrator = Some(Key::Hosted(5));
    let mut list = List::default();
    list.set_tree(tree);
    let titled = |key, name: &str, dir, title: &str| Entry {
        title: title.to_owned(),
        ..session(key, name, State::Working, dir)
    };
    let in_space = |entry: Entry| Entry {
        space_id: Some(space.clone()),
        ..entry
    };
    let entries = [
        // Named after its worktree: its title, without a mark a row may not begin with.
        titled(
            1,
            "pane",
            "/w/oso/.claude/worktrees/pane",
            "⠋ ▶ Fix the pane",
        ),
        // Named after its worktree, with no title yet: its name.
        titled(2, "old-fix", "/w/oso/.claude/worktrees/old-fix", ""),
        // Renamed: its name, whatever its title.
        titled(
            3,
            "renamed",
            "/w/oso/.claude/worktrees/stale",
            "Claude Code",
        ),
        titled(4, "elsewhere", "/x/elsewhere", "Claude Code"),
        in_space(titled(5, "oso-2", "/s/oso-2", "Claude Code")),
        in_space(titled(6, "oso-1", "/s/oso-2", "Claude Code")),
    ];
    let named = |list: &List| {
        (list.tree_names(&entries).into_iter())
            .map(|name| {
                assert_eq!(name.repository, None, "a space of one repository");
                (name.label.to_owned(), name.tag)
            })
            .collect::<Vec<_>>()
    };
    let expected = [
        ("Fix the pane", None),
        ("old-fix", None),
        ("renamed", None),
        ("elsewhere", None),
        ("oso-2", Some("orchestrator")),
        ("oso-1", Some("earlier")),
    ]
    .map(|(label, tag)| (label.to_owned(), tag));
    assert_eq!(named(&list), expected);
    // The tree's labels, though `*Spaces*` shows them by state.
    list.regroup();
    assert_eq!(named(&list), expected);
}

#[test]
fn a_session_of_a_space_of_two_repositories_names_its_own() {
    let mut tree = tree();
    tree.spaces[0].directory = Some(PathBuf::from("/s/oso-2"));
    tree.spaces[0].orchestrator = Some(Key::Hosted(3));
    tree.spaces[0].projects.push(Project {
        root: PathBuf::from("/w/site"),
        name: "site".to_owned(),
        worktrees: vec![Worktree {
            path: PathBuf::from("/w/site"),
            primary: true,
            ..Worktree::default()
        }],
    });
    let space = tree.spaces[0].id.clone();
    let mut list = List::default();
    list.set_tree(tree);
    let in_space = |entry: Entry| Entry {
        space_id: Some(space.clone()),
        ..entry
    };
    let entries = [
        session(1, "pane", State::Working, "/w/oso/.claude/worktrees/pane"),
        session(2, "copy", State::Idle, "/w/site/src"),
        // Its orchestrator, in the space's own directory, and a session of no repository known.
        in_space(session(3, "oso-2", State::Idle, "/s/oso-2")),
        session(4, "elsewhere", State::Idle, "/x/elsewhere"),
    ];
    let repositories: Vec<_> = (list.tree_names(&entries).into_iter())
        .map(|name| name.repository)
        .collect();
    assert_eq!(repositories, [Some("oso"), Some("site"), None, None]);
}
