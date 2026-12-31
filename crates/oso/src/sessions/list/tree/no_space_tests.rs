//! `No space` in the tree: its folders, what it shows folded and open, and what stays out of the
//! spaces' rows.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use std::path::Path;
use std::time::Instant;

use super::super::super::{Entry, Key, Line, List};
use super::super::Tree;
use super::super::tests::session;
use super::super::tests::spaces::{main_at, project, space};
use super::called;
use crate::sessions::state::{Reason, State};

fn free(key: u64, name: &str, state: State, dir: &str) -> Entry {
    Entry {
        no_space: true,
        ..session(key, name, state, dir)
    }
}

/// A list with one space, in front or, for `there`, with the plain side in front.
fn list(there: bool) -> List {
    let shop = space(
        1,
        "shop",
        vec![project("/w/shop", vec![main_at("/w/shop")])],
    );
    let mut list = List::default();
    list.set_tree(Tree {
        front_space: (!there).then(|| shop.id.clone()),
        no_space_front: there,
        spaces: vec![shop],
        ..Tree::default()
    });
    list
}

fn folder(path: &str) -> Line {
    Line::Folder(path.into())
}

#[test]
fn it_shows_the_folders_by_name_with_their_sessions_below_the_spaces() {
    let entries = [
        free(1, "trip", State::Idle, "/u/ann/notes"),
        free(2, "prompt", State::Idle, "/u/ann/dotfiles"),
        // In a space's repository, and still not of that space.
        free(3, "search", State::Idle, "/w/shop"),
        free(4, "week", State::Working, "/u/ann/notes"),
    ];
    let shown = list(true).render(&entries, 44, Instant::now());
    let hosted = |key| Line::Session(Key::Hosted(key));
    let from = shown
        .lines
        .iter()
        .position(|l| *l == Line::NoSpace)
        .unwrap();
    assert!(
        shown.lines[..from]
            .iter()
            .any(|l| matches!(l, Line::Space(_)))
    );
    let expected = [
        Line::NoSpace,
        folder("/u/ann/dotfiles"),
        hosted(2),
        folder("/u/ann/notes"),
        hosted(4),
        hosted(1),
        folder("/w/shop"),
        hosted(3),
    ];
    assert_eq!(shown.lines[from..], expected, "{}", shown.text);
}

#[test]
fn with_a_space_in_front_only_those_that_wait_or_failed_show() {
    let quiet = [
        free(1, "trip", State::Idle, "/u/ann/notes"),
        free(2, "prompt", State::Idle, "/u/ann/dotfiles"),
    ];
    let shown = list(false).render(&quiet, 44, Instant::now());
    assert!(shown.lines.contains(&Line::NoSpace), "{}", shown.text);
    assert!(
        !shown.lines.contains(&folder("/u/ann/notes")),
        "{}",
        shown.text
    );
    let mut asking = quiet.to_vec();
    let ask = State::NeedsInput(Reason::Question);
    asking.push(free(3, "photos", ask, "/u/ann/pictures"));
    let shown = list(false).render(&asking, 44, Instant::now());
    assert!(
        shown.lines.contains(&folder("/u/ann/pictures")),
        "{}",
        shown.text
    );
    assert!(shown.text.contains("photos"), "{}", shown.text);
    assert!(
        !shown.lines.contains(&folder("/u/ann/notes")),
        "{}",
        shown.text
    );
    assert!(shown.text.contains("2 more"), "{}", shown.text);
}

#[test]
fn the_session_shown_opens_it_and_tab_folds_it_and_a_folder() {
    let entries = [free(1, "trip", State::Idle, "/u/ann/notes")];
    let mut list = list(false);
    let notes = folder("/u/ann/notes");
    let shows = |list: &List, line: &Line| {
        let shown = list.render(&entries, 44, Instant::now());
        shown.lines.contains(line)
    };
    assert!(!shows(&list, &notes));
    list.set_shown(Some(Key::Hosted(1)), &entries);
    assert!(shows(&list, &notes));
    list.fold(&notes);
    assert!(shows(&list, &notes));
    assert!(!shows(&list, &Line::Session(Key::Hosted(1))));
    list.fold(&Line::NoSpace);
    assert!(!shows(&list, &notes));
}

#[test]
fn with_no_such_session_nothing_is_said_of_it_and_archived_ones_are_with_the_archived() {
    let none = list(true).render(&[], 44, Instant::now());
    assert!(!none.lines.contains(&Line::NoSpace));
    let archived = Entry {
        archived: true,
        ..free(1, "trip", State::Stopped, "/u/ann/notes")
    };
    let shown = list(true).render(&[archived], 44, Instant::now());
    assert!(!shown.lines.contains(&Line::NoSpace), "{}", shown.text);
    assert!(shown.text.contains("Archived"), "{}", shown.text);
}

#[test]
fn folders_of_one_name_say_what_is_above_them_until_they_differ() {
    let named = |paths: &[&str]| called(&paths.iter().map(Path::new).collect::<Vec<_>>());
    assert_eq!(named(&["/u/notes", "/u/src"]), ["notes", "src"]);
    let sep = std::path::MAIN_SEPARATOR;
    let two = |a: &str, b: &str| format!("{a}{sep}{b}");
    assert_eq!(
        named(&["/a/x/notes", "/a/y/notes", "/a/z"]),
        [two("x", "notes"), two("y", "notes"), "z".to_owned()]
    );
    assert_eq!(
        named(&["/a/x/notes", "/b/x/notes"]),
        [two("a", &two("x", "notes")), two("b", &two("x", "notes"))]
    );
    assert_eq!(named(&["/", "/u"]), ["/", "u"]);
    // One is the end of the other.
    assert_eq!(
        named(&["/notes", "/u/notes"]),
        ["notes".to_owned(), two("u", "notes")]
    );
}
