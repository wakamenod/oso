//! The tests of the float `claude` opens over the sessions where it starts (ADR 0333): its rows,
//! their order and what each stands for, made without a window.
//!
//! Must not depend on: a window, the worker's thread or the clock.

use std::collections::HashSet;
use std::path::Path;

use oso_core::complete::Candidate;

use super::{Here, NEW, Pick, SHOWN, label, new_place, rows as made};
use crate::sessions::list::{Entry, NEW_MARK, mark};
use crate::sessions::state::State;

/// An hour, in milliseconds.
const HOUR: u64 = 60 * 60 * 1000;

/// Now, in milliseconds since the epoch: a day's hours after any session below changed.
const NOW: u64 = 1_000 * HOUR;

fn entries(count: u64) -> Vec<Entry> {
    (1..=count)
        .map(|key| super::super::tests::entry(key, State::Stopped, false))
        .collect()
}

/// The sessions of `entries`, the first changed last.
fn here(entries: &[Entry]) -> Vec<Here<'_>> {
    (entries.iter().zip(1..))
        .map(|(entry, nth)| Here {
            entry,
            label: &entry.name,
            title: None,
            key: nth,
            changed: NOW - nth * HOUR,
        })
        .collect()
}

fn texts(rows: &[Candidate]) -> Vec<&str> {
    rows.iter().map(Candidate::text).collect()
}

#[test]
fn the_new_session_comes_first_then_the_sessions_newest_first() {
    let entries = entries(3);
    let mut sessions = here(&entries);
    sessions.reverse();
    let none = HashSet::new();
    let (rows, picks) = made("~/w".into(), sessions, (false, &none), NOW);
    assert_eq!(texts(&rows), [NEW, "s1", "s2", "s3"]);
    assert_eq!(rows[0].mark(), Some(NEW_MARK));
    assert_eq!(rows[1].mark(), Some(mark(State::Stopped)));
    assert_eq!(picks[NEW], Pick::New);
    assert_eq!(picks["s2"], Pick::Session(2));
    // A row whose text is the name says only its age.
    assert_eq!(
        rows[1].annotation(),
        "",
        "nothing more to match than its text"
    );
}

#[test]
fn past_ten_the_rest_wait_behind_one_row_until_something_is_typed_or_all_show() {
    let entries = entries(13);
    let none = HashSet::new();
    let (rows, picks) = made(String::new(), here(&entries), (false, &none), NOW);
    assert_eq!(rows.len(), 1 + 13 + 1);
    let last = rows.last().unwrap();
    assert_eq!(last.text(), "3 older");
    assert_eq!(picks["3 older"], Pick::Older);
    // The first ten show while nothing is typed; the rest only once something is.
    let waiting: Vec<&str> = (rows.iter())
        .filter(|row| matches!(picks.get(row.text()), Some(Pick::Session(_))))
        .skip(SHOWN)
        .map(Candidate::text)
        .collect();
    assert_eq!(waiting, ["s11", "s12", "s13"]);
    let (all, picks) = made(String::new(), here(&entries), (true, &none), NOW);
    assert_eq!(all.len(), 1 + 13, "no row for the older ones once all show");
    assert!(!picks.values().any(|pick| *pick == Pick::Older));
}

#[test]
fn a_recap_names_its_row_and_two_alike_are_told_apart_by_their_names() {
    let mut entries = entries(3);
    entries[0].recap = "Fix the parser".into();
    entries[1].recap = "Fix the parser".into();
    let none = HashSet::new();
    let (rows, picks) = made(String::new(), here(&entries), (false, &none), NOW);
    assert_eq!(
        texts(&rows),
        [NEW, "Fix the parser", "Fix the parser (s2)", "s3"]
    );
    assert_eq!(picks["Fix the parser (s2)"], Pick::Session(2));
    // Its name is matched, beside the recap.
    assert_eq!(rows[1].annotation(), "s1");
}

#[test]
fn a_marked_session_s_row_is_marked() {
    let entries = entries(2);
    let marked = HashSet::from([2]);
    let (rows, _) = made(String::new(), here(&entries), (false, &marked), NOW);
    let checked: Vec<bool> = rows.iter().map(Candidate::is_checked).collect();
    assert_eq!(checked, [false, false, true]);
}

#[test]
fn the_new_row_says_where_and_that_another_runs_there() {
    let home = Path::new("/u/me");
    let place = Path::new("/u/me/work/weather");
    assert_eq!(new_place(place, Some(home), false), "~/work/weather");
    assert_eq!(
        new_place(place, Some(home), true),
        "~/work/weather · another runs here"
    );
    assert_eq!(label(place), "Sessions in weather: ");
}

#[test]
fn claude_code_s_name_comes_before_the_recap_and_the_name_after_it() {
    let mut entries = entries(2);
    entries[0].recap = "Fix the parser".into();
    entries[1].recap = "Fix the lexer".into();
    let mut sessions = here(&entries);
    sessions[0].title = Some("Parser rewrite");
    let none = HashSet::new();
    let (rows, picks) = made(String::new(), sessions, (false, &none), NOW);
    assert_eq!(texts(&rows), [NEW, "Parser rewrite", "Fix the lexer"]);
    assert_eq!(picks["Parser rewrite"], Pick::Session(1));
    assert_eq!(rows[1].annotation(), "s1", "its name is matched beside it");
}
