//! Which worktree a session's row of `*Spaces*` hangs from, for `o` and `y` (ADR 0243).
//!
//! Must not depend on: a window, the worker or the record.

use std::path::PathBuf;

use super::hung_from;
use crate::sessions::list::{Group, Key, Line};
use crate::sessions::spaces::SpaceId;

fn space(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

fn worktree(n: u8, dir: &str) -> Line {
    Line::Worktree(
        space(n),
        PathBuf::from(format!("/r/.claude/worktrees/{dir}")),
    )
}

#[test]
fn a_session_hangs_from_the_worktree_above_its_run_of_sessions() {
    let lines = [
        Line::Title,
        Line::Space(space(1)),
        worktree(1, "a"),
        Line::Session(Key::Hosted(1)),
        Line::Session(Key::Hosted(2)),
        worktree(1, "b"),
        Line::Session(Key::Hosted(3)),
    ];
    let of = |line| hung_from(&lines, line).map(|(id, path)| (id.clone(), path.clone()));
    let a = Some((space(1), PathBuf::from("/r/.claude/worktrees/a")));
    let b = Some((space(1), PathBuf::from("/r/.claude/worktrees/b")));
    assert_eq!(of(3), a);
    assert_eq!(of(4), a, "a nested or later session of the same worktree");
    assert_eq!(of(6), b);
}

#[test]
fn a_session_under_anything_else_hangs_from_none() {
    let lines = [
        Line::Title,
        Line::Header(Group::ArchivedSpaces),
        Line::Session(Key::Hosted(1)),
        Line::Space(space(1)),
        Line::Session(Key::External(7)),
    ];
    assert_eq!(
        hung_from(&lines, 2),
        None,
        "listed by state, under a heading"
    );
    assert_eq!(hung_from(&lines, 4), None, "right under a space");
    assert_eq!(hung_from(&lines, 0), None);
    assert_eq!(hung_from(&lines, 9), None, "past the end");
}
