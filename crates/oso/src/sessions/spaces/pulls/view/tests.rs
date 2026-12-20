//! `*pulls: SPACE*`'s text: the groups and their order, the columns, the header's words, the
//! faces, what each line names, and the escaping and cutting of anyone's words.
//!
//! Must not depend on: `app`.

use std::path::PathBuf;

use proptest::prelude::*;

use oso_core::minibuffer::cells_of;
use oso_core::syntax::Highlight;

use super::{FAILED, Laid, NotAdded, Section, Seen, Target, ago, lay_out, stamp};
use crate::sessions::identity::SessionId;
use crate::sessions::spaces::SpaceId;
use crate::sessions::spaces::pulls::{PullState, SpacePull};
use crate::vcs::pr::status::PullChecks;
use crate::vcs::pr::{Counts, Review};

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

/// A pull request of repository `name`, as [`pull`].
fn pull_of(name: &str, number: u64, state: PullState, ended: Option<u64>) -> SpacePull {
    SpacePull {
        repo: format!("github.com/o/{name}"),
        root: PathBuf::from(format!("/src/{name}")),
        ..pull(number, state, ended)
    }
}

/// `pull` merged into `base` and judged `minutes` ago not to have landed.
fn not_landed(pull: SpacePull, base: &str, minutes: u64) -> SpacePull {
    SpacePull {
        base: Some(base.to_owned()),
        judged: Some(NOW - minutes * 60_000),
        ..pull
    }
}

fn landed(pull: SpacePull) -> SpacePull {
    SpacePull {
        landed: Some(1_796_560_000),
        judged: Some(NOW - 60_000),
        ..pull
    }
}

fn section(pulls: &[SpacePull]) -> Section<'_> {
    Section {
        name: "oso-2",
        pulls: pulls.iter().collect(),
        repositories: vec![("r".to_owned(), PathBuf::from("/src/r"))],
        read: Some(NOW - 60_000),
        unread: Vec::new(),
        reading: false,
        whole: true,
        open: 0,
        full: false,
        adds: true,
        not_added: None,
    }
}

/// [`section`] of a space of the repositories `r` and `web`.
fn two_repositories(pulls: &[SpacePull]) -> Section<'_> {
    Section {
        repositories: ["r", "web"]
            .map(|name| (name.to_owned(), PathBuf::from(format!("/src/{name}"))))
            .to_vec(),
        ..section(pulls)
    }
}

fn seen<'a>(
    checks: &'a dyn Fn(&SpacePull) -> Option<PullChecks>,
    gone: &'a dyn Fn(&SpacePull) -> bool,
) -> Seen<'a> {
    Seen {
        now: NOW,
        offset: 9 * 3600,
        checks,
        gone,
        columns: 58,
    }
}

fn checks(number: u64, review: Option<Review>, [pass, fail, pending]: [usize; 3]) -> PullChecks {
    PullChecks {
        number,
        draft: false,
        review,
        counts: Counts {
            pass,
            fail,
            pending,
        },
    }
}

/// The line of pull request `number`.
fn line(laid: &Laid, number: u64) -> &str {
    let (at, _) = (laid.targets.iter())
        .find(|(_, target)| target.number == number)
        .unwrap();
    laid.text.lines().nth(*at).unwrap()
}

/// The face of `words`, all of which must be in one.
fn face(laid: &Laid, words: &str) -> Option<Highlight> {
    let at = laid.text.find(words).unwrap();
    (laid.faces.iter())
        .find(|(range, _)| range.contains(&at) && range.end >= at + words.len())
        .map(|(_, face)| *face)
}

#[test]
fn they_are_grouped_by_state_the_newest_first_with_the_title_early() {
    let pulls = [
        landed(pull_of("r", 1, PullState::Merged, Some(1_796_550_000))),
        pull_of("web", 2, PullState::Closed, Some(1_796_560_000)),
        pull_of("r", 30, PullState::Open, None),
        pull_of("web", 4, PullState::Draft, None),
        not_landed(
            pull_of("web", 5, PullState::Merged, Some(1_796_540_000)),
            "develop",
            5,
        ),
    ];
    let read = |p: &SpacePull| {
        (p.number == 30).then(|| checks(30, Some(Review::ChangesRequested), [8, 2, 1]))
    };
    let laid = lay_out(
        &[two_repositories(&pulls)],
        &seen(&read, &|p| p.number == 1),
    );
    let expected = "\
oso-2   2 open, 1 merged but not landed, 2 done   read 23:01

Open
  r #30   \u{2717} 2  Title 30  changes requested   s30        b30
  web #4       Title 4   draft               s4         b4

Merged, not landed   checked 5 min ago
  web #5       Title 5   in develop          s5         b5

Landed or closed
  web #2       Title 2   closed 12-06 21:26  s2         b2
  r #1         Title 1   landed 12-06 18:40  s1 (gone)  b1
";
    assert_eq!(laid.text, expected);
    let named = laid.targets.iter().map(|(line, t)| (*line, t.number));
    let named: Vec<(usize, u64)> = named.collect();
    assert_eq!(named, [(3, 30), (4, 4), (7, 5), (10, 2), (11, 1)]);
}

/// With one repository no line names it, and no checks at all leave their column out.
#[test]
fn a_space_of_one_repository_does_not_name_it() {
    let pulls = [pull(7, PullState::Open, None)];
    let laid = lay_out(&[section(&pulls)], &seen(&|_| None, &|_| false));
    assert_eq!(line(&laid, 7), "  #7  Title 7  s7  b7");
}

/// The worst of its checks alone, each with its mark: no face is the only sign (ADR 0326).
#[test]
fn an_open_line_says_the_worst_of_its_checks_and_its_review() {
    let pulls: Vec<SpacePull> = (1..=6).map(|n| pull(n, PullState::Open, None)).collect();
    let read = |p: &SpacePull| {
        Some(match p.number {
            1 => checks(1, Some(Review::ChangesRequested), [8, 2, 1]),
            2 => checks(2, Some(Review::Required), [12, 0, 3]),
            3 => checks(3, Some(Review::Approved), [13, 0, 0]),
            // A draft: that a review is required of it says nothing more.
            4 => PullChecks {
                draft: true,
                ..checks(4, Some(Review::Required), [0, 0, 0])
            },
            5 => PullChecks {
                draft: true,
                ..checks(5, Some(Review::Approved), [0, 0, 0])
            },
            _ => return None,
        })
    };
    let laid = lay_out(&[section(&pulls)], &seen(&read, &|_| false));
    let parts = |n| {
        let line = line(&laid, n).split("  ").map(str::trim);
        line.filter(|part| !part.is_empty()).collect::<Vec<_>>()
    };
    assert_eq!(
        parts(1)[1..4],
        ["\u{2717} 2", "Title 1", "changes requested"]
    );
    assert_eq!(parts(2)[1..4], ["\u{25cf} 3", "Title 2", "review required"]);
    assert_eq!(parts(3)[1..4], ["\u{2713} 13", "Title 3", "approved"]);
    assert_eq!(parts(4)[1..3], ["Title 4", "draft"]);
    assert_eq!(parts(5)[1..3], ["Title 5", "draft, approved"]);
    assert_eq!(parts(6)[1..3], ["Title 6", "s6"]);
    for (words, role) in [
        ("\u{2717} 2", Highlight::SessionFailed),
        ("changes requested", Highlight::SessionFailed),
        ("\u{25cf} 3", Highlight::SessionWorking),
        ("\u{2713} 13", Highlight::SessionWorking),
        ("#1", Highlight::SessionRepository),
        ("Open", Highlight::SessionStrong),
    ] {
        assert_eq!(face(&laid, words), Some(role), "{words}");
    }
    assert_eq!(face(&laid, "Title 1"), None);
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
    let hand = [hand];
    let laid = lay_out(&[section(&hand)], &seen(&|_| None, &|_| true));
    assert_eq!(line(&laid, 5), "  #5  Title 5  added by hand  b5");
}

#[test]
fn the_header_says_what_is_under_way_and_each_repository_not_read() {
    let mut first = section(&[]);
    first.read = None;
    first.reading = true;
    let (r, web) = (PathBuf::from("/src/r"), PathBuf::from("/src/web"));
    let mut second = two_repositories(&[]);
    second.name = "other";
    second.read = Some(NOW - 2 * 86_400_000);
    second.whole = false;
    second.unread = vec![
        (&r, "gh took more than 10 s"),
        (&web, "gh is not logged in\n(gh auth login)"),
    ];
    let mut third = section(&[]);
    third.name = "third";
    third.read = None;
    third.unread = vec![(&r, "gh took more than 10 s")];
    let laid = lay_out(&[first, second, third], &seen(&|_| None, &|_| false));
    let expected = "\
oso-2   not read yet, reading\u{2026}

  No pull request known yet

other   read 12-04 23:02
\u{2717} r not read: gh took more than 10 s
\u{2717} web not read: gh is not logged in\\u{a}(gh auth login)

  No pull request of this space's worktrees
  None is open from a branch of the repositories read

third
\u{2717} Not read: gh took more than 10 s

  No pull request known yet
";
    assert_eq!(laid.text, expected);
    assert!(laid.targets.is_empty());
}

#[test]
fn an_empty_list_says_what_is_open_and_what_adds_it() {
    let said = |open: usize, whole: bool, adds: bool, several: bool| {
        let mut section = if several {
            two_repositories(&[])
        } else {
            section(&[])
        };
        (section.open, section.whole, section.adds) = (open, whole, adds);
        let laid = lay_out(&[section], &seen(&|_| None, &|_| false));
        let body = laid.text.split_once("\n\n").unwrap().1.to_owned();
        assert!(body.lines().all(|line| cells_of(line) <= 60), "{body}");
        (body.strip_prefix("  No pull request of this space's worktrees\n  "))
            .unwrap()
            .trim_end()
            .to_owned()
    };
    assert_eq!(
        said(5, true, true, true),
        "5 are open in its repositories: + adds one by number"
    );
    assert_eq!(
        said(1, true, true, false),
        "1 is open in its repository: + adds it by number"
    );
    assert_eq!(
        said(0, true, true, true),
        "None is open from a branch of its repositories"
    );
    assert_eq!(
        said(2, false, true, true),
        "2 are open in the repositories read: + adds one by number"
    );
    // Every space's list, where `+` adds none.
    assert_eq!(said(2, true, false, true), "2 are open in its repositories");
}

#[test]
fn a_list_gh_cut_short_says_there_may_be_more() {
    let mut section = two_repositories(&[]);
    (section.open, section.full) = (104, true);
    let laid = lay_out(&[section], &seen(&|_| None, &|_| false));
    let said = "  104 or more are open in its repositories: + adds one by number\n";
    assert!(laid.text.ends_with(said), "{}", laid.text);
}

#[test]
fn a_failed_add_stands_under_the_header_with_what_can_be_typed() {
    let failed = NotAdded {
        typed: "wbe#3\u{202e}".to_owned(),
        why: vec![
            "no repository of the space is called wbe".to_owned(),
            "Its repositories: api (o/api-server), docs, site (o/web-site), tools".to_owned(),
        ],
    };
    let mut section = two_repositories(&[]);
    section.not_added = Some(&failed);
    let laid = lay_out(std::slice::from_ref(&section), &seen(&|_| None, &|_| false));
    let expected = "\
oso-2   read 23:01
\u{2717} wbe#3\\u{202e} not added: no repository of the space is
  called wbe
  Its repositories: api (o/api-server), docs, site
  (o/web-site), tools

  No pull request of this space's worktrees
";
    assert!(laid.text.starts_with(expected), "{}", laid.text);
    // A wider list has it on fewer lines.
    let seen = Seen {
        columns: 120,
        ..seen(&|_| None, &|_| false)
    };
    let wide = lay_out(std::slice::from_ref(&section), &seen);
    let expected = "\
oso-2   read 23:01
\u{2717} wbe#3\\u{202e} not added: no repository of the space is called wbe
  Its repositories: api (o/api-server), docs, site (o/web-site), tools

";
    assert!(wide.text.starts_with(expected), "{}", wide.text);
    assert_eq!(face(&laid, "\u{2717} "), Some(FAILED));
    assert_eq!(face(&laid, "wbe#3\\u{202e} not added:"), Some(FAILED));
    assert_eq!(face(&laid, " no repository of"), None);
    assert!(
        !failed.said().contains(['\n', '\u{202e}']),
        "{}",
        failed.said()
    );
}

#[test]
fn a_worktree_with_no_session_shows_its_directory() {
    let mut alone = pull(5, PullState::Merged, None);
    alone.sessions.clear();
    let alone = [alone];
    let laid = lay_out(&[section(&alone)], &seen(&|_| None, &|_| true));
    assert_eq!(line(&laid, 5), "  #5  Title 5  merged  b5 (gone)  b5");
    // Merged and not judged: its heading does not call it landed.
    assert!(laid.text.contains("\nMerged, landed or closed\n"));
}

/// A long title, wide or not, and a long base take no more than their columns: what comes after
/// them stays in place.
#[test]
fn long_words_are_cut_by_the_cells_they_take() {
    let mut pulls = [
        pull(1, PullState::Open, None),
        not_landed(
            pull(2, PullState::Merged, None),
            "release/2026-12-with-a-long-name",
            300,
        ),
    ];
    pulls[0].title = "\u{6f22}".repeat(100);
    pulls[1].title = "x".repeat(57);
    let laid = lay_out(&[section(&pulls)], &seen(&|_| None, &|_| false));
    assert!(line(&laid, 1).contains("\u{6f22}\u{2026}"));
    assert!(line(&laid, 2).contains(&format!(
        "{}\u{2026}  in release/2026-12-with\u{2026}  s2",
        "x".repeat(55)
    )));
    let before = |n: u64| cells_of(line(&laid, n).split_once(&format!("s{n}")).unwrap().0);
    assert_eq!(before(1), before(2));
    assert!(laid.text.contains("Merged, not landed   checked 5 h ago\n"));
}

#[test]
fn a_time_gone_by_is_in_one_unit() {
    let minute = 60_000;
    for (ms, said) in [
        (0, "0 min"),
        (119 * minute, "119 min"),
        (120 * minute, "2 h"),
        (2879 * minute, "47 h"),
        (2880 * minute, "2 d"),
    ] {
        assert_eq!(ago(ms), said);
    }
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
        prop_assert_eq!(laid.text.lines().count(), 4);
        let override_ = '\u{202e}';
        prop_assert!(!laid.text.contains(override_));
        prop_assert_eq!(laid.targets.len(), 1);
        prop_assert_eq!(laid.targets[0].0, 3);
        // The faces cover whole characters of the text, in order.
        let mut end = 0;
        for (range, _) in &laid.faces {
            prop_assert!(range.start >= end && laid.text.get(range.clone()).is_some());
            end = range.end;
        }
    }
}
