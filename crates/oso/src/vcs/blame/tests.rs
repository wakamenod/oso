//! Reading `git blame --porcelain`: lines and their commits, names, a group's later lines, what
//! no commit has, a cut, the ages over the file's span, the arguments, and any bytes.
//!
//! Must not depend on: `app`, `dispatch` or winit.

use proptest::prelude::*;

use super::{AGES, Blame, Commit, Source, args, parse};

const A: &str = "1111111111111111111111111111111111111111";
const B: &str = "2222222222222222222222222222222222222222";
const ZERO: &str = "0000000000000000000000000000000000000000";

/// Porcelain for three lines: the first two of commit `A`, a group, the third no commit's.
fn porcelain() -> Vec<u8> {
    format!(
        "{A} 1 1 2\nauthor Ann\nauthor-mail <a@a>\nauthor-time 100\nauthor-tz +0000\nsummary first\nfilename a.txt\n\tone\n\
         {A} 2 2\n\ttwo\r\n\
         {ZERO} 3 3 1\nauthor Not Committed Yet\nauthor-time 999\nfilename a.txt\n\tthree\n"
    )
    .into_bytes()
}

#[test]
fn each_line_has_its_commit_name_and_text() {
    let blame = parse(&porcelain(), 10);
    assert_eq!(blame.commits.len(), 2);
    assert_eq!(blame.commits[0].id, A);
    assert_eq!(blame.commits[0].author, b"Ann");
    assert_eq!(blame.commits[0].time, 100);
    assert!(!blame.commits[0].uncommitted);
    assert!(blame.commits[1].uncommitted);
    let texts: Vec<&[u8]> = blame
        .lines
        .iter()
        .map(|line| line.text.as_slice())
        .collect();
    // A carriage return before the line break is no part of the line.
    assert_eq!(texts, [&b"one"[..], b"two", b"three"]);
    assert_eq!(
        blame
            .lines
            .iter()
            .map(|line| line.commit)
            .collect::<Vec<_>>(),
        [0, 0, 1]
    );
    // A group's later line, with no `filename` of its own, keeps its commit's.
    let names: Vec<&[u8]> = (blame.lines.iter())
        .map(|line| blame.names[line.name].as_slice())
        .collect();
    assert_eq!(names, [&b"a.txt"[..], b"a.txt", b"a.txt"]);
    assert!(!blame.cut);
}

#[test]
fn a_line_from_an_older_name_keeps_that_name() {
    let text = format!(
        "{A} 1 1 1\nauthor A\nauthor-time 1\nfilename old.txt\n\tone\n\
         {B} 1 2 1\nauthor B\nauthor-time 2\nfilename new.txt\n\ttwo\n\
         {A} 2 3 1\nfilename old.txt\n\tthree\n"
    );
    let blame = parse(text.as_bytes(), 10);
    let names: Vec<&[u8]> = (blame.lines.iter())
        .map(|line| blame.names[line.name].as_slice())
        .collect();
    assert_eq!(names, [&b"old.txt"[..], b"new.txt", b"old.txt"]);
}

#[test]
fn lines_past_what_is_kept_are_cut() {
    let blame = parse(&porcelain(), 2);
    assert_eq!(blame.lines.len(), 2);
    assert!(blame.cut);
}

#[test]
fn what_does_not_parse_is_skipped() {
    let text = format!("nonsense\n\tno header\nxyz 1 2\n{A} one two\n{A} 1 1 1\n\tkept\n");
    let blame = parse(text.as_bytes(), 10);
    assert_eq!(blame.lines.len(), 1);
    assert_eq!(blame.lines[0].text, b"kept");
}

fn commit(time: i64, uncommitted: bool) -> Commit {
    Commit {
        id: String::new(),
        author: Vec::new(),
        time,
        uncommitted,
    }
}

#[test]
fn the_ages_spread_over_the_files_span_newest_first() {
    let blame = Blame {
        commits: vec![
            commit(1800, false),
            commit(0, false),
            commit(1799, false),
            commit(900, false),
            commit(100, false),
            commit(5000, true),
        ],
        ..Blame::default()
    };
    // The newest is the first age and the oldest the last; within a step's span, the step.
    assert_eq!(
        blame.ages(),
        [Some(0), Some(AGES - 1), Some(0), Some(8), Some(16), None]
    );
}

#[test]
fn one_time_or_none_takes_the_first_age() {
    let same = Blame {
        commits: vec![commit(7, false), commit(7, false)],
        ..Blame::default()
    };
    assert_eq!(same.ages(), [Some(0), Some(0)]);
    let none = Blame {
        commits: vec![commit(7, true)],
        ..Blame::default()
    };
    assert_eq!(none.ages(), [None]);
}

#[test]
fn the_arguments_give_the_text_or_the_commit_and_the_path_after_dashes() {
    let words = |source| {
        (args(b"dir/a b.txt", &source).into_iter())
            .map(|word| String::from_utf8(word).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        words(Source::Text),
        [
            "blame",
            "--porcelain",
            "--no-textconv",
            "--contents",
            "-",
            "--",
            "dir/a b.txt"
        ]
    );
    assert_eq!(
        words(Source::Commit(A.into())),
        [
            "blame",
            "--porcelain",
            "--no-textconv",
            A,
            "--",
            "dir/a b.txt"
        ]
    );
}

proptest! {
    #[test]
    fn any_bytes_parse_within_bounds(bytes in proptest::collection::vec(any::<u8>(), 0..2048)) {
        let blame = parse(&bytes, 5);
        prop_assert!(blame.lines.len() <= 5);
        for line in &blame.lines {
            prop_assert!(line.commit < blame.commits.len());
            prop_assert!(line.name < blame.names.len());
        }
        let ages = blame.ages();
        prop_assert_eq!(ages.len(), blame.commits.len());
        prop_assert!(ages.iter().flatten().all(|age| *age < AGES));
    }

    #[test]
    fn any_times_take_an_age(times in proptest::collection::vec(any::<i64>(), 1..20)) {
        let blame = Blame {
            commits: times.iter().map(|time| commit(*time, false)).collect(),
            ..Blame::default()
        };
        let ages = blame.ages();
        prop_assert!(ages.iter().all(|age| age.is_some_and(|age| age < AGES)));
        let newest = times.iter().max().copied();
        for (time, age) in times.iter().zip(&ages) {
            if Some(*time) == newest {
                prop_assert_eq!(*age, Some(0));
            }
        }
    }
}
