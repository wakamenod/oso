//! Which worktree a session's row of `*Spaces*` is in, for `o` and `y` (ADR 0243).
//!
//! Must not depend on: a window, the worker or the record.

use std::path::PathBuf;

use crate::app::sessions::watch::view::View;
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
        Line::Blank,
        Line::Space(space(1)),
        worktree(1, "a"),
        Line::Session(Key::Hosted(1)),
        Line::Session(Key::Hosted(2)),
        worktree(1, "b"),
        Line::Session(Key::Hosted(3)),
    ];
    let view = View::of_rows(lines.to_vec(), Vec::new());
    let of = |line| {
        view.worktree_at(line)
            .map(|(id, path)| (id.clone(), path.clone()))
    };
    let a = Some((space(1), PathBuf::from("/r/.claude/worktrees/a")));
    let b = Some((space(1), PathBuf::from("/r/.claude/worktrees/b")));
    assert_eq!(of(3), a);
    assert_eq!(of(4), a, "a nested or later session of the same worktree");
    assert_eq!(of(6), b);
}

#[test]
fn a_session_under_anything_else_hangs_from_none() {
    let lines = [
        Line::Blank,
        Line::Header(Group::ArchivedSpaces),
        Line::Session(Key::Hosted(1)),
        Line::Space(space(1)),
        Line::Session(Key::External(7)),
    ];
    let view = View::of_rows(lines.to_vec(), Vec::new());
    assert_eq!(
        view.worktree_at(2),
        None,
        "listed by state, under a heading"
    );
    assert_eq!(view.worktree_at(4), None, "right under a space");
    assert_eq!(view.worktree_at(0), None);
    assert_eq!(view.worktree_at(9), None, "past the end");
}

/// A worktree and its only session in one row (ADR 0140, "A calm pane, as amended"): the keys
/// find the worktree from that row, whatever heading is above it, and from a session nested
/// under it.
#[test]
fn a_session_that_shares_its_worktree_s_row_finds_it() {
    let path = |dir: &str| PathBuf::from(format!("/r/.claude/worktrees/{dir}"));
    let lines = vec![
        Line::Space(space(1)),
        Line::Session(Key::Hosted(9)),
        worktree(1, "a"),
        Line::Session(Key::Hosted(1)),
        Line::Session(Key::Hosted(2)),
        // Right under another worktree's sessions, with a second line and a nested session.
        Line::Session(Key::Hosted(3)),
        Line::Session(Key::Hosted(3)),
        Line::Session(Key::Hosted(4)),
        Line::Session(Key::Hosted(5)),
        // And a heading under such a row: its session is in its own worktree.
        worktree(1, "d"),
        Line::Session(Key::Hosted(6)),
    ];
    let merged = vec![(5, space(1), path("b")), (8, space(1), path("c"))];
    let view = View::of_rows(lines, merged);
    let own = |found: Option<(&SpaceId, &PathBuf)>| found.map(|(_, path)| path.clone());
    let at: Vec<_> = (0..11).map(|line| own(view.worktree_at(line))).collect();
    let (a, b, c) = (Some(path("a")), Some(path("b")), Some(path("c")));
    // The orchestrator's row is in no worktree.
    assert_eq!(at[1], None);
    assert_eq!(at[3..9], [&a, &a, &b, &b, &b, &c].map(Clone::clone));
    assert_eq!(at[10], Some(path("d")));
    // The rows that are the worktree's too: both lines of `b`'s, not its nested session's.
    let shared: Vec<_> = (0..11).map(|line| own(view.merged_at(line))).collect();
    assert_eq!(shared[5..9], [b.clone(), b, None, c]);
    assert!(shared[..5].iter().chain(&shared[9..]).all(Option::is_none));
}
