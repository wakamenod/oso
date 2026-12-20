//! What `*Spaces*` opens and folds by itself, what the person's own folds and `S-TAB` do, and
//! that nothing moves while the pane has their keys (ADR 0140, "A calm pane, as amended").
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use std::time::Instant;

use oso_core::syntax::Highlight;

use super::tests::ASK;
use super::tree::tests::session;
use super::tree::tests::spaces::{main_at, project, space};
use super::{Entry, Group, Key, Line, List, Tree, Worktree};
use crate::sessions::spaces::SpaceId;
use crate::sessions::state::State;

/// Three spaces, each of one repository with two worktrees `x` and `y`: `front`, in front,
/// `other` and `third`.
fn tree() -> Tree {
    let of = |n: u8, name: &str| {
        let root = format!("/w/{name}");
        let linked = |dir: &str| Worktree {
            path: format!("{root}/wt/{dir}").into(),
            branch: Some(dir.to_owned()),
            ..Worktree::default()
        };
        let worktrees = vec![main_at(&root), linked("x"), linked("y")];
        space(n, name, vec![project(&root, worktrees)])
    };
    Tree {
        spaces: vec![of(1, "front"), of(2, "other"), of(3, "third")],
        front_space: Some(id(1)),
        ..Tree::default()
    }
}

fn id(n: u8) -> SpaceId {
    SpaceId::from_random([n; 16])
}

fn list() -> List {
    let mut list = List::default();
    list.set_tree(tree());
    list
}

/// A session of space `other`, in its worktree `dir`.
fn other(n: u64, dir: &str, state: State) -> Entry {
    let mut entry = session(
        n,
        &format!("{dir}-{n}"),
        state,
        &format!("/w/other/wt/{dir}"),
    );
    entry.space_id = Some(id(2));
    entry
}

/// The rows of `other`'s section, without what is past a name: its mark and name.
fn section(list: &List, entries: &[Entry]) -> Vec<String> {
    let rendered = list.render(entries, 44, Instant::now());
    let first = |line: &Line| *line == Line::Space(id(2));
    let from = rendered.lines.iter().position(first).unwrap();
    (rendered.text.lines().zip(&rendered.lines).skip(from))
        .enumerate()
        .take_while(|(n, (_, line))| *n == 0 || !matches!(line, Line::Space(_) | Line::Blank))
        .map(|(_, (row, _))| row.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

#[test]
fn a_space_behind_the_one_in_front_opens_by_itself_to_what_waits_or_failed() {
    let list = list();
    let idle = [other(1, "x", State::Idle), other(2, "y", State::Stopped)];
    assert_eq!(section(&list, &idle), ["▸ other 2"]);
    // What works, is done or is to review does not open it: its row says so.
    for (state, said) in [
        (State::Working, "▸ other ▶ 1"),
        (State::ReadyForReview, "▸ other ◆ 1"),
        (State::Done, "▸ other ● 1"),
    ] {
        let entries = [other(1, "x", State::Idle), other(2, "y", state)];
        assert_eq!(section(&list, &entries), [said], "{state}");
    }
    // One that waits, or failed, does, and shows alone; idle again, it folds.
    let waits = [other(1, "x", State::Idle), other(2, "y", ASK)];
    let open = ["▾ other 1 more", "⚠ y y-2 now", "approval"];
    assert_eq!(section(&list, &waits), open);
    let failed = [other(1, "x", State::Idle), other(2, "y", State::Failed)];
    let open = ["▾ other 1 more", "✗ y y-2 failed · now"];
    assert_eq!(section(&list, &failed), open);
    assert_eq!(section(&list, &idle), ["▸ other 2"]);
    // The order never changes for it.
    let rendered = list.render(&waits, 44, Instant::now());
    let spaces: Vec<&Line> = (rendered.lines.iter())
        .filter(|line| matches!(line, Line::Space(_)))
        .collect();
    assert_eq!(spaces, [1, 2, 3].map(|n| Line::Space(id(n))).each_ref());
}

/// A heading says at its right what it hides, each state with its count, the most urgent first:
/// folded, of all it has; open by itself, of the sessions it does not show, idle ones only where
/// nothing else is hidden.
#[test]
fn a_heading_says_each_state_it_hides_the_most_urgent_first() {
    let mut list = list();
    let entries = [
        other(1, "x", State::Done),
        other(2, "y", ASK),
        other(3, "y", State::Working),
        other(4, "x", State::Idle),
        other(5, "y", State::Done),
        other(6, "x", State::ReadyForReview),
    ];
    let rows = section(&list, &entries);
    assert_eq!(rows, ["▾ other ▶ 1 ◆ 1 ● 2", "⚠ y y-2 now", "approval"]);
    list.fold(&Line::Space(id(2)));
    assert_eq!(section(&list, &entries)[0], "▾ other", "it hides none");
    list.fold(&Line::Space(id(2)));
    assert_eq!(section(&list, &entries), ["▸ other ⚠ 1 ▶ 1 ◆ 1 ● 2"]);
}

/// A narrow heading gives up the least urgent states first, then its name's cells; each state
/// keeps its own face, and the first one's mark alone is lit.
#[test]
fn a_narrow_heading_gives_up_the_least_urgent_states() {
    let mut list = list();
    let entries = [
        other(1, "x", State::Done),
        other(2, "y", ASK),
        other(3, "y", State::Failed),
    ];
    list.fold(&Line::Space(id(2)));
    let _ = section(&list, &entries);
    list.fold(&Line::Space(id(2)));
    list.set_blink(Some(true), None);
    let row = |width: usize| {
        let rendered = list.render(&entries, width, Instant::now());
        let at = (rendered.lines.iter()).position(|line| *line == Line::Space(id(2)));
        (
            rendered.text.lines().nth(at.unwrap()).unwrap().to_owned(),
            rendered,
        )
    };
    let (text, rendered) = row(44);
    assert!(text.ends_with("⚠  1   ✗  1   ●  1"), "{text}");
    let start = rendered.text.find(&text).unwrap();
    let face = |needle: char| {
        let at = start + text.find(needle).unwrap();
        (rendered.highlights.iter())
            .find(|(range, _)| range.contains(&at))
            .map(|(_, face)| *face)
    };
    assert_eq!(face('⚠'), Some(Highlight::SessionAlertLit));
    assert_eq!(face('✗'), Some(Highlight::SessionFailed));
    assert_eq!(face('●'), None);
    assert!(row(24).0.ends_with("⚠  1   ✗  1"), "{}", row(24).0);
    assert!(row(15).0.ends_with("⚠  1"), "{}", row(15).0);
}

#[test]
fn a_session_run_outside_oso_opens_no_space() {
    let mut entry = other(1, "x", State::Failed);
    entry.key = Key::External(7);
    assert_eq!(section(&list(), &[entry]), ["▸ other 1"]);
}

#[test]
fn the_space_in_front_shows_all_it_holds_and_with_none_in_front_all_do() {
    let mut list = list();
    let entries = [other(1, "x", State::Idle), other(2, "y", State::Working)];
    let whole = ["▾ other", "○ x x-1 now", "▶ y y-2 now"];
    let sorted = |mut rows: Vec<String>| {
        rows[1..].sort();
        rows
    };
    let mut front = tree();
    front.front_space = Some(id(2));
    for front_space in [Some(id(2)), None] {
        front.front_space = front_space;
        list.set_tree(front.clone());
        assert_eq!(
            sorted(section(&list, &entries)),
            sorted(whole.map(str::to_owned).to_vec())
        );
    }
}

#[test]
fn what_the_person_folded_or_opened_stays_whatever_is_busy_or_in_front() {
    let mut list = list();
    let idle = [other(1, "x", State::Idle)];
    let busy = [other(1, "x", State::Idle), other(2, "y", ASK)];
    // Opened by hand while idle: all of it, and still when it is busy, then not.
    assert_eq!(section(&list, &idle).len(), 1);
    list.fold(&Line::Space(id(2)));
    assert_eq!(
        section(&list, &idle),
        ["▾ other", "○ x x-1 now", "▸ 1 other worktree"]
    );
    assert!(section(&list, &busy).contains(&"○ x x-1 now".to_owned()));
    // Folded by hand: it stays folded while a session in it waits, and its row says so.
    list.fold(&Line::Space(id(2)));
    assert_eq!(section(&list, &busy), ["▸ other ⚠ 1"]);
    // In front and behind again: still.
    let mut front = tree();
    front.front_space = Some(id(2));
    list.set_tree(front);
    assert_eq!(section(&list, &busy), ["▸ other ⚠ 1"]);
    list.set_tree(tree());
    assert_eq!(section(&list, &busy), ["▸ other ⚠ 1"]);
    // Once more: back to what the list shows by itself.
    list.fold(&Line::Space(id(2)));
    assert_eq!(
        section(&list, &busy),
        ["▾ other 1 more", "⚠ y y-2 now", "approval"]
    );
    assert_eq!(section(&list, &idle), ["▸ other 1"]);
}

/// On each state of a space's row, `TAB` changes what shows: none is a key that does nothing.
#[test]
fn tab_on_a_space_goes_round_all_it_can_show() {
    let mut list = list();
    let busy = [other(1, "x", State::Idle), other(2, "y", ASK)];
    let firsts = |list: &List| section(list, &busy)[0].clone();
    let mut seen = vec![firsts(&list)];
    for _ in 0..3 {
        list.fold(&Line::Space(id(2)));
        seen.push(firsts(&list));
    }
    assert_eq!(
        seen,
        ["▾ other 1 more", "▾ other", "▸ other ⚠ 1", "▾ other 1 more"]
    );
    // With nothing busy, folded and open in turn.
    let idle = [other(1, "x", State::Idle)];
    let mut list = self::list();
    let mut rows = Vec::new();
    for _ in 0..4 {
        rows.push(section(&list, &idle).len());
        list.fold(&Line::Space(id(2)));
    }
    assert_eq!(rows, [1, 3, 1, 3]);
}

#[test]
fn s_tab_folds_all_then_opens_all_then_leaves_it_to_the_list() {
    let mut list = list();
    let entries = [other(1, "x", State::Idle), other(2, "y", State::Working)];
    let by_itself = list.render(&entries, 44, Instant::now()).text;
    // The person's own folds go with it.
    let others = Line::Header(Group::Quiet(id(1), "/w/front".into()));
    let _ = section(&list, &entries);
    list.fold(&others);
    assert_ne!(
        list.render(&entries, 44, Instant::now()).text,
        by_itself,
        "open"
    );
    list.fold(&Line::Space(id(1)));
    list.fold(&Line::Space(id(2)));
    let _ = section(&list, &entries);
    let folds = |list: &List| {
        let text = list.render(&entries, 44, Instant::now()).text;
        (text.matches('▸').count(), text.matches('▾').count())
    };
    assert!(list.cycle_folds());
    assert_eq!(folds(&list), (3, 0));
    assert!(list.cycle_folds());
    // Each space, and the worktrees with no session in two of them.
    assert_eq!(folds(&list), (0, 5));
    assert!(list.cycle_folds());
    assert_eq!(list.render(&entries, 44, Instant::now()).text, by_itself);
    // By state there is nothing for it to fold.
    list.regroup();
    assert!(!list.cycle_folds());
}

/// While the pane has the person's keys nothing opens, folds or goes from under point by itself;
/// once it has not, the list looks again.
#[test]
fn while_the_pane_has_the_keys_nothing_opens_or_folds_by_itself() {
    let mut list = list();
    let idle = other(1, "x", State::Idle);
    let quiet = [idle.clone(), other(2, "y", State::Idle)];
    assert_eq!(section(&list, &quiet), ["▸ other 2"]);
    list.hold(true);
    // A session that comes to wait in a folded space: its row says so, and stays folded.
    let asks = [idle.clone(), other(2, "y", ASK)];
    assert_eq!(section(&list, &asks), ["▸ other ⚠ 1"]);
    list.hold(false);
    assert_eq!(
        section(&list, &asks),
        ["▾ other 1 more", "⚠ y y-2 now", "approval"]
    );
    // Answered, then idle: its row stays while the keys are there, and the space open.
    list.hold(true);
    assert_eq!(section(&list, &quiet), ["▾ other 1 more", "○ y y-2 now"]);
    // Another that comes to wait in an open space comes in, not one that works.
    let works = [other(1, "x", State::Working), other(2, "y", State::Idle)];
    assert_eq!(section(&list, &works), ["▾ other ▶ 1", "○ y y-2 now"]);
    let both = [other(1, "x", State::Failed), other(2, "y", State::Idle)];
    assert_eq!(section(&list, &both).len(), 3);
    // The person's own fold is done at once.
    list.fold(&Line::Space(id(2)));
    list.fold(&Line::Space(id(2)));
    assert_eq!(section(&list, &quiet).len(), 1);
    list.fold(&Line::Space(id(2)));
    list.hold(false);
    assert_eq!(section(&list, &quiet), ["▸ other 2"]);
}

#[test]
fn another_space_in_front_is_shown_though_the_pane_has_the_keys() {
    let mut list = list();
    let entries = [other(1, "x", State::Idle)];
    assert_eq!(section(&list, &entries).len(), 1);
    list.hold(true);
    let mut front = tree();
    front.front_space = Some(id(2));
    list.set_tree(front);
    assert_eq!(section(&list, &entries).len(), 3);
}

#[test]
fn the_session_shown_opens_what_hides_it_until_folded_by_hand() {
    let mut list = list();
    let mut lead = other(1, "x", State::Stopped);
    lead.name = "lead".into();
    let mut child = other(2, "x", State::Stopped);
    child.parent = Some(Key::Hosted(1));
    let also = other(3, "x", State::Stopped);
    let entries = [lead, child, also];
    let has_child = |list: &List| {
        section(list, &entries)
            .iter()
            .any(|row| row.contains("x-2"))
    };
    list.fold(&Line::Session(Key::Hosted(1)));
    assert_eq!(section(&list, &entries), ["▸ other 3"]);
    // Its space, its worktree, whose sessions all stopped, and the session it is nested under.
    list.set_shown(Some(Key::Hosted(2)), &entries);
    assert!(has_child(&list), "{:?}", section(&list, &entries));
    // Folded by hand while it stays shown, it stays folded.
    list.fold(&Line::Space(id(2)));
    list.set_shown(Some(Key::Hosted(2)), &entries);
    assert_eq!(section(&list, &entries).len(), 1);
    // Gone to again, it opens again.
    list.set_shown(None, &entries);
    list.set_shown(Some(Key::Hosted(2)), &entries);
    assert!(has_child(&list), "{:?}", section(&list, &entries));
}

/// A file shown, in no session: what had opened for the last one folds again, as the list by
/// itself has it, but not while the pane has the person's keys, and not what they opened.
#[test]
fn with_no_session_shown_what_had_opened_for_the_last_one_folds_again() {
    let mut list = list();
    let entries = [other(1, "x", State::Idle)];
    let rows = |list: &List| section(list, &entries).len();
    list.set_shown(Some(Key::Hosted(1)), &entries);
    assert_eq!(rows(&list), 3);
    list.set_shown(None, &entries);
    assert_eq!(section(&list, &entries), ["▸ other 1"]);

    // With the person's keys in the pane it waits for them to go.
    list.set_shown(Some(Key::Hosted(1)), &entries);
    list.hold(true);
    assert_eq!(rows(&list), 3);
    list.set_shown(None, &entries);
    assert_eq!(rows(&list), 3);
    list.hold(false);
    list.set_shown(None, &entries);
    assert_eq!(rows(&list), 1);

    // Shown again before they go, it stays after.
    list.set_shown(Some(Key::Hosted(1)), &entries);
    list.hold(true);
    list.set_shown(None, &entries);
    list.set_shown(Some(Key::Hosted(1)), &entries);
    list.hold(false);
    assert_eq!(rows(&list), 3);

    // `TAB` twice leaves it to the list again (ADR 0140), so it folds once left.
    list.fold(&Line::Space(id(2)));
    list.fold(&Line::Space(id(2)));
    assert_eq!(rows(&list), 3);
    list.set_shown(None, &entries);
    assert_eq!(rows(&list), 1);

    // Opened by hand before the person went to its session, it stays open after.
    list.fold(&Line::Space(id(2)));
    assert_eq!(rows(&list), 3);
    list.set_shown(Some(Key::Hosted(1)), &entries);
    list.set_shown(None, &entries);
    assert_eq!(rows(&list), 3);
}

/// From a session to a file in another space and back, `S-TAB` in between: its space opens each
/// time the person goes to it, `S-TAB` acts on every space, and its last turn leaves them to the
/// list again, which has only the space in front open.
#[test]
fn going_to_a_file_in_another_space_and_back_folds_and_opens_the_session_s() {
    let mut list = list();
    let entries = [other(1, "x", State::Idle)];
    let rows = |list: &List| section(list, &entries).len();
    for _ in 0..2 {
        list.set_shown(Some(Key::Hosted(1)), &entries);
        assert_eq!(rows(&list), 3, "gone to");
        list.set_shown(None, &entries);
        assert_eq!(rows(&list), 1, "left");
    }
    // `S-TAB` with the file shown: all folded, all open with the worktree of no session too, and
    // as the list has it.
    for shown in [1, 4, 1] {
        list.cycle_folds();
        assert_eq!(rows(&list), shown);
    }
    // All folded, then gone to: it opens, and once left it folds again.
    list.cycle_folds();
    list.set_shown(Some(Key::Hosted(1)), &entries);
    assert_eq!(rows(&list), 3);
    list.set_shown(None, &entries);
    assert_eq!(rows(&list), 1);
    // All open, it stays so when left.
    list.cycle_folds();
    list.set_shown(Some(Key::Hosted(1)), &entries);
    list.set_shown(None, &entries);
    assert_eq!(rows(&list), 4);
}

/// A group is as a space: `Archived` folds again once its session is shown no more.
#[test]
fn with_no_session_shown_the_group_of_the_last_one_folds_again() {
    let mut list = list();
    let mut gone = other(1, "x", State::Stopped);
    gone.archived = true;
    let entries = [gone];
    let open = |list: &List| {
        let text = list.render(&entries, 44, Instant::now()).text;
        text.contains("▾ Archived")
    };
    list.set_shown(Some(Key::Hosted(1)), &entries);
    assert!(open(&list));
    list.hold(true);
    list.set_shown(None, &entries);
    assert!(open(&list), "held");
    list.hold(false);
    assert!(!open(&list));

    // Opened by hand before the person went to its session, it stays open after.
    list.fold(&Line::Header(Group::Archived));
    list.set_shown(Some(Key::Hosted(1)), &entries);
    list.set_shown(None, &entries);
    assert!(open(&list));
}

/// In a space that asks a worktree of several shows as one row with its session that does, and
/// its nested ones under the session that started them only where that shows too.
#[test]
fn a_space_that_asks_shows_no_session_that_does_not() {
    let list = list();
    let mut nested = other(2, "x", State::Failed);
    nested.parent = Some(Key::Hosted(1));
    let entries = [
        other(1, "x", State::Idle),
        nested,
        other(3, "x", State::Idle),
    ];
    let rows = section(&list, &entries);
    assert_eq!(rows, ["▾ other 2 more", "✗ x x-2 failed · now"]);
    let rendered = list.render(&entries, 44, Instant::now());
    assert_eq!(rendered.merged.len(), 1, "{}", rendered.text);
}

#[test]
fn groups_start_folded_and_open_by_hand() {
    let mut list = list();
    let mut gone = other(1, "x", State::Stopped);
    gone.archived = true;
    let rows = |list: &List| {
        list.render(std::slice::from_ref(&gone), 44, Instant::now())
            .text
    };
    assert!(rows(&list).contains("▸ Archived"));
    list.fold(&Line::Header(Group::Archived));
    assert!(rows(&list).contains("▾ Archived") && rows(&list).contains("x-1"));
    list.fold(&Line::Header(Group::Archived));
    assert!(rows(&list).contains("▸ Archived"));
}
