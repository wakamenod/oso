//! A row of `*Spaces*` at any width (ADR 0140, "A calm pane, as amended"): its name, what it
//! says after it, its state's word and its age, which of them a narrow row gives up first, and
//! the second line of one that waits.
//!
//! Must not depend on: `app` or `dispatch`; plain data in, text out.

use std::time::{Duration, Instant};

use oso_core::syntax::{Highlight, Highlights};

use super::page::says_more;
use super::tests::{ASK, entry};
use super::{Entry, Key, Line, List, cells};
use crate::sessions::state::{Reason, State};

/// The rows of `entry`, five minutes in its state, `width` wide: by state, or, `in_space`, in
/// the worktree it has to itself.
fn rows(entry: &Entry, width: usize, in_space: bool) -> Vec<String> {
    let now = entry.since + Duration::from_secs(300);
    let mut list = List::by_state();
    if in_space {
        list = List::default();
        list.set_tree(super::tree::tests::tree());
    }
    let rendered = list.render(std::slice::from_ref(entry), width, now);
    for row in rendered.text.lines() {
        assert!(cells(row) <= width, "{width}: {row:?}");
    }
    (rendered.text.lines().zip(&rendered.lines))
        .filter(|(_, line)| **line == Line::Session(entry.key))
        .map(|(row, _)| row.to_owned())
        .collect()
}

/// A session of the worktree `pane`, called as it is.
fn pane(state: State) -> Entry {
    Entry {
        dir: Some("/w/oso/.claude/worktrees/pane".into()),
        branch: None,
        space: String::new(),
        ..entry(1, "pane", state, Instant::now())
    }
}

#[test]
fn a_row_ends_in_its_state_s_word_only_where_its_mark_may_not_say_it() {
    let cases = [
        (State::Working, "5m", "5m"),
        (State::Idle, "5m", "5m"),
        (ASK, "5m", "5m"),
        (State::Failed, "failed · 5m", "5m"),
        (State::TurnFailed, "failed · 5m", "5m"),
        (State::Done, "done · 5m", "5m"),
        (State::ReadyForReview, "to review · 5m", "5m"),
        (State::Stopped, "stopped · 5m", "5m"),
    ];
    for (state, in_space, by_state) in cases {
        let row = &rows(&pane(state), 50, true)[0];
        assert!(row.ends_with(&format!("  {in_space}")), "{row:?}");
        assert_eq!(cells(row), 49, "one cell free at the edge");
        // By state its group's heading says it.
        let row = &rows(&pane(state), 50, false)[0];
        assert!(row.ends_with(&format!("   {by_state}")), "{row:?}");
    }
    // What its screen said may be old, whatever it was.
    for state in [State::Working, ASK, State::Idle, State::Done] {
        let mut stale = pane(state);
        stale.stale_screen = true;
        for in_space in [true, false] {
            let row = &rows(&stale, 50, in_space)[0];
            assert!(row.ends_with("  may be old · 5m"), "{row:?}");
        }
    }
}

#[test]
fn only_one_that_waits_or_did_not_resume_takes_a_second_line() {
    for state in [
        State::Failed,
        State::TurnFailed,
        State::Working,
        State::ReadyForReview,
        State::Done,
        State::Idle,
        State::Stopped,
    ] {
        assert_eq!(rows(&pane(state), 44, true).len(), 1, "{state}");
    }
    let needs = [
        (Reason::Permission, "approval"),
        (Reason::Question, "question"),
        (Reason::Plan, "plan"),
        (Reason::Elicitation, "input"),
        (Reason::Dialog, "dialog"),
        (Reason::Startup, "start"),
    ];
    for (reason, word) in needs {
        let mut asking = pane(State::NeedsInput(reason));
        asking.recap = "Bash: ls".into();
        let said = rows(&asking, 44, true);
        assert_eq!(said[1..], [format!("      {word} · Bash: ls")]);
        asking.recap.clear();
        assert_eq!(rows(&asking, 44, true)[1..], [format!("      {word}")]);
    }
    let mut left = pane(State::Stopped);
    let why = "not resumed: repository not trusted; trust-project, then session-resume";
    left.not_resumed = Some(why.into());
    assert_eq!(rows(&left, 90, true)[1..], [format!("      {why}")]);
    // A narrow list says what, and is cut before how.
    assert!(rows(&left, 44, true)[1].contains("repository not trusted"));
    left.state = State::Working;
    assert_eq!(rows(&left, 90, true).len(), 1, "it runs");
}

#[test]
fn a_narrow_row_gives_up_the_word_then_what_it_says_after_its_name_then_its_age() {
    let mut review = pane(State::ReadyForReview);
    review.name = "survey".into();
    let mut tree = super::tree::tests::tree();
    tree.spaces[0].projects[0].worktrees[2].path = "/w/oso/wt/chore-survey-hook".into();
    tree.spaces[0].projects[0].worktrees[2].pull = Some("#7".into());
    review.dir = Some("/w/oso/wt/chore-survey-hook".into());
    let mut list = List::default();
    list.set_tree(tree);
    let now = review.since + Duration::from_secs(300);
    let row = |width| {
        let rendered = list.render(std::slice::from_ref(&review), width, now);
        let at = (rendered.lines.iter()).position(|line| *line == Line::Session(review.key));
        rendered.text.lines().nth(at.unwrap()).unwrap().to_owned()
    };
    let said = |width: usize| {
        row(width)
            .split_whitespace()
            .skip(1)
            .collect::<Vec<_>>()
            .join(" ")
    };
    assert_eq!(said(44), "chore-survey-hook #7 to review · 5m");
    // The word goes before the name is cut, which leaves room for the rest.
    assert_eq!(said(36), "chore-survey-hook #7 5m");
    assert_eq!(said(30), "chore-survey-hook 5m");
    assert_eq!(
        said(24),
        "chore-su…hook 5m",
        "twelve cells of the name at least"
    );
    assert_eq!(said(18), "chore-s…ook", "then the age goes");
}

/// Its mark says a session stopped, and nothing else on the row that its worktree's work landed:
/// the word after it goes first. Its own name and the branch are not said (ADR 0140, as amended).
#[test]
fn a_pull_request_outlasts_the_state_s_word() {
    let mut stopped = pane(State::Stopped);
    stopped.name = "pane-work".into();
    stopped.dir = Some("/w/oso/.claude/worktrees/pane".into());
    let mut tree = super::tree::tests::tree();
    tree.spaces[0].projects[0].worktrees[2].pull = Some("PR #7 landed".into());
    let mut list = List::default();
    list.set_tree(tree);
    let now = stopped.since + Duration::from_secs(300);
    let said = |width| {
        let rendered = list.render(std::slice::from_ref(&stopped), width, now);
        let row = (rendered.text.lines())
            .find(|row| row.contains("■"))
            .unwrap();
        row.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(said(80), "pane PR #7 landed stopped · 5m");
    assert_eq!(said(44), "pane PR #7 landed stopped · 5m");
    assert_eq!(said(34), "pane PR #7 landed 5m");
    assert_eq!(said(26), "pane stopped · 5m", "no room for it");
}

#[test]
fn a_warning_outlasts_the_state_s_word_and_shortens_the_name() {
    // A session run outside oso says so in a space, and not by state or in `Other projects`,
    // where its heading or its directory does.
    let mut outside = pane(State::Stopped);
    outside.key = Key::External(4242);
    for width in 24..80 {
        let row = &rows(&outside, width, true)[0];
        assert!(row.contains("pane  outside"), "{width}: {row:?}");
        assert!(row.ends_with("5m"), "{width}: {row:?}");
    }
    // In a worktree of a long name: the name is cut for it.
    let dir = "/w/oso/wt/chore-survey-review-lifecycle-hook";
    let mut tree = super::tree::tests::tree();
    tree.spaces[0].projects[0].worktrees[2].path = dir.into();
    let mut list = List::default();
    list.set_tree(tree);
    let mut long = outside.clone();
    long.dir = Some(dir.into());
    let now = long.since + Duration::from_secs(300);
    for width in 30..60 {
        let rendered = list.render(std::slice::from_ref(&long), width, now);
        let at = (rendered.lines.iter()).position(|l| *l == Line::Session(long.key));
        let row = rendered.text.lines().nth(at.unwrap()).unwrap();
        assert!(
            row.contains("  outside") && row.ends_with("5m"),
            "{width}: {row:?}"
        );
        assert!(row.contains("  chore-"), "{width}: {row:?}");
    }
    assert!(
        !rows(&outside, 44, false)[0].contains("outside"),
        "by state"
    );
}

#[test]
fn by_state_a_row_says_where_it_runs_and_that_it_is_pinned() {
    let mut pinned = entry(1, "fix", State::Idle, Instant::now());
    pinned.pinned = true;
    let row = &rows(&pinned, 60, false)[0];
    assert!(row.starts_with("   ○  fix  oso  main  pinned "), "{row:?}");
    // Its branch only where its name does not say it.
    pinned.branch = Some("worktree-fix".into());
    let row = &rows(&pinned, 60, false)[0];
    assert!(row.starts_with("   ○  fix  oso  pinned "), "{row:?}");
}

/// Of a right edge, an age and a plain count are faint, with the dot before an age; the state's word,
/// a tag and a count beside a state's mark are as they were (ADR 0354, step 6).
#[test]
fn an_age_and_a_plain_count_are_faint_and_the_word_before_an_age_is_quiet() {
    let faces = |right: &str, looked_up: &str| {
        let [word, looked_up] =
            crate::sessions::list::push::edge_faces(10..10 + right.len(), right, looked_up);
        assert_eq!(
            (word.1, looked_up.1),
            (Highlight::SessionQuiet, Highlight::SessionFaint)
        );
        [word.0, looked_up.0].map(|at| right[at.start - 10..at.end - 10].to_owned())
    };
    assert_eq!(faces("4m", "4m"), ["", "4m"]);
    assert_eq!(faces("failed · 4m", "4m"), ["failed", " · 4m"]);
    assert_eq!(faces("old?", "4m"), ["old?", ""]);
    assert_eq!(faces("1 more", "1 more"), ["", "1 more"]);
    assert_eq!(faces("", ""), ["", ""]);
    // On the page: a group's count, and a row's age.
    let t = Instant::now();
    let shown = List::by_state().render(&[entry(1, "fix", State::Idle, t)], 44, t);
    let faint: Vec<&str> = (shown.highlights.iter())
        .filter(|(_, face)| *face == Highlight::SessionFaint)
        .map(|(range, _)| &shown.text[range.clone()])
        .collect();
    assert_eq!(faint, ["1", "now"], "{}", shown.text);
}

#[test]
fn an_external_session_is_quiet_throughout_and_never_spins() {
    let t = Instant::now();
    let mut external = entry(9, "other", State::Working, t);
    external.key = Key::External(4242);
    let mut list = List::by_state();
    list.set_spin(Some(3));
    let shown = list.render(&[external], 44, t);
    let row = shown.text.lines().nth(2).unwrap();
    assert!(row.starts_with("   ▶  other"), "{row}");
    let start = shown.text.find(row).unwrap();
    for (at, c) in row.char_indices().filter(|(_, c)| *c != ' ') {
        let face = (shown.highlights.iter()).find(|(range, _)| range.contains(&(start + at)));
        // Its age is only looked up (ADR 0354).
        let wanted = if at < row.rfind("now").unwrap() {
            Highlight::SessionQuiet
        } else {
            Highlight::SessionFaint
        };
        assert_eq!(face.map(|(_, f)| *f), Some(wanted), "{c}");
    }
    assert!(shown.spinning.is_empty());
}

#[test]
fn a_branch_or_a_name_is_said_only_where_it_says_more() {
    let more = |said: &str, names: &[&str], slug: &str| says_more(said, names, slug);
    for (said, slug) in [
        ("api", ""),
        ("refs/heads/api", ""),
        ("worktree-api", ""),
        ("login/api", "login"),
        ("API", ""),
    ] {
        assert_eq!(more(said, &["db", "api"], slug), None, "{said}");
    }
    assert_eq!(more("fix/rate_limits", &["fix-rate-limits"], ""), None);
    // Another space's slug, or one it only begins with, is no part of the name.
    for said in ["login/api", "loginapi", "api-2"] {
        let slug = if said == "loginapi" { "login" } else { "other" };
        assert_eq!(more(said, &["api"], slug), Some(said.to_owned()));
    }
    assert_eq!(more("refs/heads/a\u{202e}b", &[], ""), Some("ab".into()));
    assert_eq!(more("", &[], ""), None);
}

/// The faces set at once are those the rows gave one by one, on each beat and in each grouping.
#[test]
fn the_faces_of_the_text_are_those_of_its_rows() {
    let t = Instant::now();
    let states = [ASK, State::Failed, State::Working, State::Done, State::Idle];
    let entries: Vec<Entry> = (0..20)
        .map(|n| {
            let mut entry = entry(n, &format!("修正-{n}"), states[n as usize % 5], t);
            entry.recap = "Bash".into();
            entry.remote = n % 4 == 0;
            entry
        })
        .collect();
    for (by_state, lit) in [(true, true), (true, false), (false, true)] {
        let mut list = List::default();
        list.set_tree(super::tree::tests::tree());
        if by_state {
            list.regroup();
        }
        list.set_blink(Some(lit), None);
        for width in [24, 44, 80] {
            let shown = list.render(&entries, width, t);
            let mut faces = Highlights::new(shown.text.len());
            for (range, face) in &shown.highlights {
                faces.replace(range.clone(), [(range.len(), Some(*face))]);
            }
            let at_once = shown.faces();
            for at in 0..shown.text.len() {
                assert_eq!(
                    at_once.at(at),
                    faces.at(at),
                    "{width}, {at}: {}",
                    shown.text
                );
            }
        }
    }
}

#[test]
fn a_name_with_a_line_break_stays_on_its_row() {
    let t = Instant::now();
    let mut entry = entry(1, "one\ntwo", State::Idle, t);
    entry.space = "three\nfour".into();
    let shown = List::by_state().render(&[entry], 44, t);
    assert_eq!(
        shown.text.lines().count(),
        shown.lines.len(),
        "{}",
        shown.text
    );
    assert!(shown.text.contains("○  one  three  main"), "{}", shown.text);
}

/// The words oso says of a native session at work, the longest of each kind.
const DOES: [&str; 6] = [
    "Edit",
    "Read ×3",
    "thinking",
    "compacting",
    "Agent ×99+",
    "99+ tools",
];

/// A native session at work that does `does`.
fn at_work(does: &str) -> Entry {
    Entry {
        doing: Some(does.to_owned()),
        ..pane(State::Working)
    }
}

#[test]
fn a_native_session_at_work_says_what_it_does_before_its_age() {
    for in_space in [true, false] {
        for does in DOES {
            let row = &rows(&at_work(does), 44, in_space)[0];
            assert!(row.ends_with(&format!("  {does} · 5m")), "{row:?}");
            assert_eq!(cells(row), 43, "one cell free at the edge");
        }
        // Nothing between two words, and a session whose tools oso does not know: its age.
        for doing in [Some(String::new()), None] {
            let quiet = Entry {
                doing,
                ..pane(State::Working)
            };
            let row = &rows(&quiet, 44, in_space)[0];
            assert!(row.ends_with("  5m") && !row.contains('·'), "{row:?}");
        }
    }
    // Only at work, and not where its state may be old.
    for state in [State::Idle, State::Done, State::Failed, State::Stopped, ASK] {
        let mut other = at_work("Edit");
        other.state = state;
        let said = rows(&other, 44, true);
        assert!(!said[0].contains("Edit"), "{said:?}");
    }
    let mut stale = at_work("Edit");
    stale.stale_screen = true;
    assert!(rows(&stale, 44, true)[0].ends_with("  may be old · 5m"));
}

/// Whatever it does, or nothing, what is left of the word's place is the same at every width:
/// its name, a pull request and a warning, whole or cut, or the place is given up.
#[test]
fn what_a_session_does_moves_nothing_on_its_row() {
    let dir = "/w/oso/wt/chore-survey-lifecycle-hook";
    let mut tree = super::tree::tests::tree();
    tree.spaces[0].projects[0].worktrees[2].path = dir.into();
    tree.spaces[0].projects[0].worktrees[2].pull = Some("PR #7 ✓".into());
    let mut list = List::default();
    list.set_tree(tree);
    // Where one nested under it waits, folded, its row warns of it.
    list.fold(&Line::Session(at_work("").key));
    let mut given_up = 0;
    for warned in [false, true] {
        for width in 24..90 {
            let row = |does: &str| {
                let mut top = at_work(does);
                top.name = "survey".into();
                top.dir = Some(dir.into());
                let mut waits = entry(9, "survey-check", ASK, top.since);
                waits.dir = top.dir.clone();
                waits.parent = Some(top.key);
                let now = top.since + Duration::from_secs(300);
                let entries = if warned { vec![top, waits] } else { vec![top] };
                let entry = &entries[0];
                let rendered = list.render(&entries, width, now);
                let at = (rendered.lines.iter()).position(|l| *l == Line::Session(entry.key));
                rendered.text.lines().nth(at.unwrap()).unwrap().to_owned()
            };
            let none = row("");
            let left = none
                .strip_suffix("5m")
                .unwrap_or(&none)
                .trim_end()
                .to_owned();
            for does in DOES {
                let row = row(does);
                if row == none {
                    given_up += 1;
                    continue;
                }
                let rest = row.strip_suffix(&format!("{does} · 5m"));
                let rest = rest.unwrap_or_else(|| panic!("{width}: {row:?}"));
                assert_eq!(rest.trim_end(), left, "{width}: {row:?}");
            }
            // The place goes whole: for one word or for all.
            let said = DOES.iter().filter(|does| row(does) != none).count();
            assert!([0, DOES.len()].contains(&said), "{width}: {said}");
        }
    }
    assert!(given_up > 0, "no width is too narrow for the place");
}

/// A pull request outlasts the word, as its mark says the session works; the session's own name
/// and the branch are not said (ADR 0140, as amended).
#[test]
fn a_pull_request_outlasts_what_the_session_does() {
    let mut working = at_work("Edit");
    working.name = "pane-work".into();
    let mut tree = super::tree::tests::tree();
    tree.spaces[0].projects[0].worktrees[2].pull = Some("PR #7 landed".into());
    let mut list = List::default();
    list.set_tree(tree);
    let now = working.since + Duration::from_secs(300);
    let said = |width| {
        let rendered = list.render(std::slice::from_ref(&working), width, now);
        let row = (rendered.text.lines())
            .find(|row| row.contains("pane"))
            .unwrap();
        row.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(said(80), "pane PR #7 landed Edit · 5m");
    assert_eq!(said(44), "pane PR #7 landed Edit · 5m");
    assert_eq!(said(38), "pane PR #7 landed 5m");
}

/// By state only the space's name says where a session runs: what it does gives way to it.
#[test]
fn by_state_a_space_outlasts_what_the_session_does() {
    let mut working = at_work("Edit");
    working.space = "shop front".into();
    let said = |width| {
        let row = rows(&working, width, false)[0].clone();
        row.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(said(60), "pane shop front Edit · 5m");
    assert_eq!(said(40), "pane shop front Edit · 5m", "room for both");
    assert_eq!(said(36), "pane shop front 5m");
    assert_eq!(said(24), "pane 5m");
}
