//! Tests of what the tree calls each session, as the session switches list it (ADR 0136, as
//! amended): its title under the worktree it is named after, its name elsewhere, and its tag in
//! its space's own directory, whatever the list is grouped by.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, names out.

use std::path::PathBuf;

use super::super::{Entry, Key, List};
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
            .map(|name| (name.label, name.tag))
            .collect::<Vec<_>>()
    };
    let expected = [
        ("Fix the pane", None),
        ("old-fix", None),
        ("renamed", None),
        ("elsewhere", None),
        ("oso-2", Some("orchestrator")),
        ("oso-1", Some("earlier")),
    ];
    assert_eq!(named(&list), expected);
    // The tree's labels, though `*Spaces*` shows them by state.
    list.regroup();
    assert_eq!(named(&list), expected);
}
