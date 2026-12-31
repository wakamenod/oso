//! A repository that holds the home directory takes only what is at its root (ADR 0136).
//!
//! Must not depend on: `app` or `dispatch`; paths alone, never the person's own home directory.

use std::path::{Path, PathBuf};

use super::super::tests::add;
use super::super::{SpaceId, Spaces};
use super::Home;

const HOME: &str = "/u/ann";

fn at(spaces: &mut Spaces, place: &str) -> String {
    let at = spaces.join(Path::new(place), None, 1).unwrap();
    spaces.get(at).unwrap().name().to_owned()
}

/// Spaces that know the home directory, with `ids` for new ones and one of each of `roots`.
fn spaces(ids: u8, roots: &[&str]) -> Spaces {
    let mut spaces = Spaces::default();
    spaces.set_home(Home::at([PathBuf::from(HOME)]));
    let fresh = (100..100 + ids).map(|n| SpaceId::from_random([n; 16]));
    spaces.recall(Vec::new(), fresh.collect(), false);
    for root in roots {
        add(&mut spaces, root);
    }
    spaces
}

#[test]
fn a_home_directorys_space_takes_only_sessions_started_right_in_it() {
    let mut spaces = spaces(3, &[HOME, "/u/ann/src/api"]);
    assert_eq!(at(&mut spaces, HOME), "ann");
    assert_eq!(
        at(&mut spaces, "/u/ann/notes"),
        "notes",
        "a space of its own"
    );
    assert_eq!(
        at(&mut spaces, "/u/ann/notes/old"),
        "notes",
        "as below any other"
    );
    assert_eq!(at(&mut spaces, "/u/ann/src/api/crates"), "api");
}

#[test]
fn a_space_above_the_home_directory_takes_none_below_it_either() {
    let mut spaces = spaces(2, &["/u"]);
    assert_eq!(at(&mut spaces, "/u/ann/notes"), "notes");
    assert_eq!(at(&mut spaces, "/u"), "u");
}

#[test]
fn files_and_other_programs_sessions_below_the_home_directory_are_in_no_space() {
    let spaces = spaces(0, &[HOME, "/u/ann/src/api"]);
    let named = |path: &str| {
        let at = spaces.of_path(Path::new(path))?;
        Some(spaces.get(at)?.name().to_owned())
    };
    assert_eq!(named(HOME).as_deref(), Some("ann"));
    assert_eq!(named("/u/ann/"), Some("ann".to_owned()));
    assert_eq!(named("/u/ann/notes/a.md"), None);
    assert_eq!(named("/u/ann/src/api/a.rs").as_deref(), Some("api"));
}

#[test]
fn either_spelling_of_the_home_directory_counts_and_a_name_that_starts_the_same_does_not() {
    let home = Home::at(["/home/ann", "/data/ann", "/home/ann"].map(PathBuf::from));
    for root in ["/home/ann", "/data/ann", "/data", "/"] {
        assert!(home.is_held_by(Path::new(root)), "{root}");
    }
    for root in ["/home/an", "/home/ann/src", "/data/ann2"] {
        assert!(!home.is_held_by(Path::new(root)), "{root}");
    }
    assert!(!Home::default().is_held_by(Path::new("/")), "not known");
}

#[test]
fn a_project_below_the_home_directory_is_not_offered_as_it() {
    let spaces = spaces(0, &[HOME, "/u/ann/src/api"]);
    let above = |root: &str| spaces.member_above(Path::new(root));
    assert_eq!(above("/u/ann/notes"), None);
    let api = Some(PathBuf::from("/u/ann/src/api"));
    assert_eq!(above("/u/ann/src/api/crates"), api);
    assert_eq!(above("/u/ann/src/api"), None, "itself");
}

#[test]
fn the_home_directorys_space_searches_its_worktrees_and_own_directory_alone() {
    let mut spaces = spaces(0, &[HOME, "/u/ann/src/api"]);
    let side = PathBuf::from("/u/ann/side");
    spaces.hold_worktree(0, &side, 1);
    let roots = |at: usize| spaces.search_roots(spaces.stored(at).unwrap());
    assert_eq!(roots(0), [side]);
    assert_eq!(roots(1), [PathBuf::from("/u/ann/src/api")]);
}
