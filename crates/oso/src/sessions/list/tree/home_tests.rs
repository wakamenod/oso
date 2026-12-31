//! The home directory's space in the tree (ADR 0136): a session of its own shows in it wherever it
//! runs, and any other only right in the home directory.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::super::{Entry, Key, Line, List};
use super::tests::session;
use super::tests::spaces::{main_at, project, space};
use super::{Home, Tree};
use crate::sessions::state::State;

fn tree() -> Tree {
    Tree {
        spaces: vec![space(
            1,
            "ann",
            vec![project("/u/ann", vec![main_at("/u/ann")])],
        )],
        home: Home::at([PathBuf::from("/u/ann")]),
        ..Tree::default()
    }
}

#[test]
fn a_session_already_in_the_home_directorys_space_stays_in_its_rows() {
    let tree = tree();
    let ours = Some(tree.spaces[0].id.clone());
    let mut kept = session(1, "kept", State::Idle, "/u/ann/notes");
    kept.space_id = ours;
    let outside = Entry {
        key: Key::External(7),
        ..session(0, "outside", State::Idle, "/u/ann/notes")
    };
    let right_there = Entry {
        key: Key::External(8),
        ..session(0, "right-there", State::Idle, "/u/ann")
    };
    let mut list = List::default();
    list.set_tree(tree);
    let shown = list.render(&[kept, outside, right_there], 44, Instant::now());
    let shows = |key: Key| shown.lines.contains(&Line::Session(key));
    assert!(shows(Key::Hosted(1)), "{}", shown.text);
    assert!(shows(Key::External(8)), "{}", shown.text);
    // In `Other projects`, which is folded.
    assert!(!shows(Key::External(7)), "{}", shown.text);
    assert!(shown.text.contains("Other projects"), "{}", shown.text);
}

#[test]
fn a_directory_below_the_home_directory_is_of_no_repository_of_its_space() {
    let tree = tree();
    assert!(tree.holding(Path::new("/u/ann")).is_some());
    assert!(tree.holding(Path::new("/u/ann/notes")).is_none());
}
