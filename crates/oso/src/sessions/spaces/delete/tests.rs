//! The plan of deleting closed spaces: its refusals, its words and its one question.
//!
//! Must not depend on: the disk or the UI; these are values.

use std::path::PathBuf;

use super::disk::{Looked, Moved, Place};
use super::{Row, question, refusal, text};
use crate::sessions::spaces::SpaceId;

const DAY: u64 = 24 * 60 * 60 * 1000;

fn row(n: u8, label: &str, place: Option<Place>) -> Row {
    Row {
        id: SpaceId::from_random([n; 16]),
        label: label.into(),
        issue: String::new(),
        changed: DAY,
        looked: place.map(|place| Looked {
            place,
            handoff: true,
            instructions: Ok(3),
        }),
        done: None,
    }
}

#[test]
fn an_open_space_one_with_a_worktree_or_a_live_session_is_refused() {
    assert_eq!(
        refusal("Login", true, 0, 0).as_deref(),
        Some("Space \"Login\" is open: close or finish it first")
    );
    assert_eq!(
        refusal("Login", false, 2, 0).as_deref(),
        Some("Space \"Login\" still holds 2 worktrees: finish it, or remove them first")
    );
    assert!(
        refusal("Login", false, 0, 1)
            .unwrap()
            .contains("a session not archived")
    );
    assert_eq!(refusal("Login", false, 0, 0), None);
}

#[test]
fn the_plan_names_each_space_and_where_its_directory_goes() {
    let to = PathBuf::from("/s/.deleted/12-login-20261212");
    let mut login = row(1, "Login #12", Some(Place::Aside(to.clone())));
    login.issue = "github.com/acme/web#12".into();
    let kept = row(
        2,
        "Old",
        Some(Place::Kept("another directory is there".into())),
    );
    let rows = [login, kept];
    let shown = text(&rows, 41 * DAY);
    assert!(
        shown.starts_with("Delete closed spaces\n\n  Login #12\n"),
        "{shown}"
    );
    assert!(
        shown.contains(
            "    issue github.com/acme/web#12 \u{b7} closed 40 days ago \u{b7} handoff.md there \u{b7} instructions: 3 lines\n"
        ),
        "{shown}"
    );
    assert!(
        shown.contains("    its directory moves to /s/.deleted/12-login-20261212\n"),
        "{shown}"
    );
    assert!(
        shown.contains("    kept: another directory is there\n"),
        "{shown}"
    );
    assert!(shown.contains("y or x asks once"), "{shown}");
    assert_eq!(
        question(&rows).as_deref(),
        Some("Delete space \"Login #12\"? Its directory moves to .deleted beside it")
    );
    // Once done, the row says where it went.
    let mut done = rows[0].clone();
    done.done = Some(Ok(Moved {
        to: Some(to),
        instructions: Ok(true),
    }));
    assert!(text(&[done], 41 * DAY).contains(
        "deleted: its directory is at /s/.deleted/12-login-20261212, its instructions in instructions.md there"
    ));
}

#[test]
fn several_are_asked_about_at_once_and_none_while_reading() {
    let rows = [
        row(1, "A", Some(Place::Missing)),
        row(2, "B", Some(Place::None)),
    ];
    assert_eq!(
        question(&rows).as_deref(),
        Some("Delete 2 closed spaces? Their directories move to .deleted beside them")
    );
    let reading = [row(1, "A", None)];
    assert_eq!(question(&reading), None);
    assert!(text(&reading, DAY).contains("Reading their directories"));
    let kept = [row(1, "A", Some(Place::Kept("shared".into())))];
    assert_eq!(question(&kept), None);
    assert!(text(&kept, DAY).contains("Nothing here can be deleted"));
}
