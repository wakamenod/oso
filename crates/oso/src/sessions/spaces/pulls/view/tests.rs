//! `*pulls: SPACE*`'s text: the order, the columns, the header's words, what each line names,
//! and the escaping of anyone's words.
//!
//! Must not depend on: `app`.

use std::path::PathBuf;

use proptest::prelude::*;

use super::{Section, Seen, Target, lay_out, stamp};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{PullState, SpacePull};

/// 2026-12-06 14:02 UTC, in ms.
const NOW: u64 = 1_796_565_720_000;

fn pull(number: u64, state: PullState, ended: Option<u64>) -> SpacePull {
    let id = SessionId::parse("0000000a-0000-4000-8000-000000000000").unwrap();
    SpacePull {
        space: SpaceId::from_random([1; 16]),
        repo: "github.com/o/r".to_owned(),
        root: PathBuf::from("/src/r"),
        number,
        branch: format!("b{number}"),
        title: format!("Title {number}"),
        state,
        created: Some(1_796_500_000),
        ended,
        worktree: PathBuf::from(format!("/src/r/.claude/worktrees/b{number}")),
        sessions: vec![(id, format!("s{number}"))],
        read: NOW - 60_000,
        base: None,
        head: None,
        merge: None,
        landed: None,
        judged: None,
        by_hand: false,
    }
}

fn section<'a>(pulls: &'a [SpacePull]) -> Section<'a> {
    Section {
        name: "oso-2",
        pulls: pulls.iter().collect(),
        read: Some(NOW - 60_000),
        why: None,
        reading: false,
    }
}

fn seen<'a>(
    open_line: &'a dyn Fn(&SpacePull) -> Option<String>,
    gone: &'a dyn Fn(&SpacePull) -> bool,
) -> Seen<'a> {
    Seen {
        now: NOW,
        offset: 9 * 3600,
        open_line,
        gone,
    }
}

#[test]
fn open_ones_come_first_then_the_newest_ended() {
    let pulls = [
        pull(1, PullState::Merged, Some(1_796_550_000)),
        pull(2, PullState::Closed, Some(1_796_560_000)),
        pull(3, PullState::Open, None),
        pull(4, PullState::Draft, None),
    ];
    let line = |p: &SpacePull| (p.number == 3).then(|| "PR #3 open, approved ✓ 2".to_owned());
    let laid = lay_out(&[section(&pulls)], &seen(&line, &|p| p.number == 1));
    let lines: Vec<&str> = laid.text.lines().collect();
    assert_eq!(lines[0], "Pull requests of oso-2, read 23:01 (1 min ago)");
    assert_eq!(lines[1], "");
    assert!(lines[2].starts_with("  #4  draft"), "{}", lines[2]);
    assert!(
        lines[3].starts_with("  #3  open, approved ✓ 2"),
        "{}",
        lines[3]
    );
    assert!(
        lines[4].starts_with("  #2  closed 12-06 21:26"),
        "{}",
        lines[4]
    );
    assert!(lines[5].contains("s1 (gone)"), "{}", lines[5]);
    assert!(lines[5].ends_with("Title 1"), "{}", lines[5]);
    let numbers: Vec<u64> = laid.targets.iter().map(|(_, t)| t.number).collect();
    assert_eq!(numbers, [4, 3, 2, 1]);
    assert_eq!(laid.at(2).map(|t| t.number), Some(4));
    assert_eq!(laid.at(0), None);
    // The columns line up.
    let at = |line: &str| oso_core::minibuffer::cells_of(&line[..line.find(" b").unwrap()]);
    assert!(lines[2..].iter().all(|line| at(line) == at(lines[2])));
}

#[test]
fn a_line_s_address_is_built_from_the_record() {
    let target = Target {
        repo: "github.com/o/r".to_owned(),
        number: 7,
        root: PathBuf::from("/src/r"),
    };
    assert_eq!(target.address(), "https://github.com/o/r/pull/7");
}

/// One added by hand says so in place of a worktree, which it has none of, and is never gone.
#[test]
fn one_added_by_hand_says_so() {
    let mut hand = pull(5, PullState::Open, None);
    hand.by_hand = true;
    hand.sessions.clear();
    hand.worktree = PathBuf::from("/src/r");
    let laid = lay_out(&[section(&[hand])], &seen(&|_| None, &|_| true));
    let line = laid.text.lines().nth(2).unwrap();
    assert!(line.contains("  added by hand  "), "{line}");
    assert!(!line.contains("(gone)"), "{line}");
}

#[test]
fn the_header_says_why_and_what_is_under_way() {
    let none: [SpacePull; 0] = [];
    let mut first = section(&none);
    first.read = None;
    first.reading = true;
    let mut second = section(&none);
    second.name = "other";
    second.why = Some("gh is not logged in (gh auth login)".to_owned());
    let laid = lay_out(&[first, second], &seen(&|_| None, &|_| false));
    assert_eq!(
        laid.text,
        "Pull requests of oso-2, not read yet; reading…\n\n  No pull request known yet\n\n\
         Pull requests of other, read 23:01 (1 min ago); the last read gave nothing: gh is not \
         logged in (gh auth login)\n\n  No pull request known yet\n"
    );
    assert!(laid.targets.is_empty());
}

#[test]
fn a_worktree_with_no_session_shows_its_directory() {
    let mut alone = pull(5, PullState::Merged, None);
    alone.sessions.clear();
    let laid = lay_out(&[section(&[alone])], &seen(&|_| None, &|_| true));
    assert!(
        laid.text.contains("  b5  b5 (gone)  Title 5"),
        "{}",
        laid.text
    );
}

#[test]
fn a_stamp_is_local() {
    assert_eq!(stamp(1_796_565_720, 0), "12-06 14:02");
    assert_eq!(stamp(1_796_565_720, 10 * 3600), "12-07 00:02");
    assert_eq!(stamp(1_796_565_720, -15 * 3600), "12-05 23:02");
}

proptest! {
    #[test]
    fn anyone_s_words_cannot_break_a_line(
        title in "\\PC{0,80}|[\\n\\r\\u{2028}\\u{202e}\\t]{1,4}",
        branch in "[a-z\\n\\u{202e}]{1,10}",
        name in "\\PC{0,20}|\\n",
    ) {
        let mut p = pull(9, PullState::Open, None);
        p.title = title;
        p.branch = branch;
        p.sessions[0].1 = name;
        let pulls = [p];
        let laid = lay_out(&[section(&pulls)], &seen(&|_| None, &|_| false));
        prop_assert_eq!(laid.text.lines().count(), 3);
        let override_ = '\u{202e}';
        prop_assert!(!laid.text.contains(override_));
        prop_assert_eq!(laid.targets.len(), 1);
        prop_assert_eq!(laid.targets[0].0, 2);
    }
}

/// A merged line says whether it landed, and how old a judgment that it has not is (ADR 0275).
#[test]
fn a_merged_line_says_whether_it_landed() {
    let mut short = pull(1, PullState::Merged, Some(1_796_550_000));
    short.base = Some("develop".to_owned());
    short.judged = Some(NOW - 5 * 60_000);
    let mut landed = pull(2, PullState::Merged, Some(1_796_550_000));
    landed.landed = Some(1_796_560_000);
    landed.judged = Some(NOW - 60_000);
    let pulls = [short, landed];
    let laid = lay_out(&[section(&pulls)], &seen(&|_| None, &|_| false));
    let line = |n: u64| {
        let lines: Vec<&str> = laid.text.lines().collect();
        lines[laid.targets.iter().find(|(_, t)| t.number == n).unwrap().0].to_owned()
    };
    let short = line(1);
    assert!(
        short.contains("merged into develop, not landed 12-06 18:40, checked 5 min ago"),
        "{short}"
    );
    let landed = line(2);
    assert!(landed.contains("  landed 12-06 18:40  "), "{landed}");
    assert!(!landed.contains("checked"), "{landed}");
}
