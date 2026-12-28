//! Which space a directory's session would join, and whether that one has, or had, an orchestrator.
//!
//! Must not depend on: the app; the joining itself is `tests`'s.

use std::path::Path;

use super::tests::{add, editor};
use super::{Spaces, Stored};
use crate::sessions::identity::SessionId;

/// What refuses a start on opencode by its directory (ADR 0341, step 9.2): the directory alone says it, as
/// the session that asks may be of another space.
#[test]
fn a_directory_of_a_space_that_has_or_had_an_orchestrator_is_told_from_a_plain_ones() {
    let mut spaces = Spaces::default();
    let led = |spaces: &Spaces, place: &str| {
        (spaces.joined_at(Path::new(place))).is_some_and(Stored::had_orchestrator)
    };
    let plain = add(&mut spaces, "/src/web");
    let at = add(&mut spaces, "/src/api");
    spaces.hold_worktree(plain, Path::new("/wt/web"), 2);
    // Of a plain space's repository, but held by the other.
    spaces.hold_worktree(at, Path::new("/src/web/.claude/worktrees/fix"), 2);
    let its = [
        "/src/api",
        "/src/api/.claude/worktrees/not-held",
        "/src/web/.claude/worktrees/fix",
    ];
    let others = [
        "/src/web",
        "/src/web/.claude/worktrees/x",
        "/wt/web",
        "/tmp",
    ];
    assert!(
        its.iter().all(|place| !led(&spaces, place)),
        "none has one yet"
    );

    let who = |n: u8| SessionId::from_random([n; 16]);
    spaces.set_orchestrator(at, who(1), 3);
    for place in its {
        assert!(led(&spaces, place), "{place}");
    }
    for place in others {
        assert!(!led(&spaces, place), "{place}");
    }
    // Replaced, and with none in its place.
    spaces.set_orchestrator(at, who(2), 4);
    assert!(led(&spaces, its[0]));
    spaces.archive(&mut editor(), at, 5).unwrap();
    assert!(!led(&spaces, its[0]), "a closed space is joined by none");
}
