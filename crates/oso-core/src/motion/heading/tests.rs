//! Tests that Org's heading motions here go where Org 9.8.10's go: every case of
//! `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for synthetic documents in
//! several fold states, each state rebuilt here from the hidden text Emacs printed; and that a
//! motion stays within its budget.
//!
//! Must not depend on: `buffer`, `window` or `editor`.

use super::{HeadingError, HeadingMotion, move_by_headings};
use crate::display_map::{DisplayMap, DisplaySnapshot, TabWidth};
use crate::motion::WalkBudget;
use crate::rope::Rope;
use crate::selection::Selection;

const CORPUS: &str = include_str!("corpus.txt");

/// `text` with `runs` hidden, each behind Org's placeholder.
fn folded(text: &str, runs: &[(usize, usize)]) -> DisplaySnapshot {
    let mut map = DisplayMap::new(&Rope::from(text), TabWidth::default());
    for &(start, end) in runs {
        assert!(map.fold(start..end, " ▼"), "{start}-{end} folds");
    }
    map.snapshot()
}

/// A key of the corpus as a motion and its count: `C-u 2`, `C-u -` and `C-u 0` give 2, -1
/// and 0, and `C-c C-p` and `C-c C-b` go back.
fn motion(key: &str) -> (HeadingMotion, isize) {
    let n = match key.rsplit_once(" C-c ").map(|(prefix, _)| prefix) {
        Some("C-u 2") => 2,
        Some("C-u -") => -1,
        Some("C-u 0") => 0,
        _ => 1,
    };
    match &key[key.len() - 1..] {
        "n" => (HeadingMotion::NextVisible, n),
        "p" => (HeadingMotion::NextVisible, -n),
        "f" => (HeadingMotion::SameLevel, n),
        "b" => (HeadingMotion::SameLevel, -n),
        "u" => (HeadingMotion::Up, n),
        _ => panic!("an unknown key: {key}"),
    }
}

/// Where a motion from `from` goes here, and what it signals, as the corpus writes it.
fn result(display: &DisplaySnapshot, key: &str, from: usize) -> String {
    let (motion, n) = motion(key);
    let mut selection = Selection::at(from);
    let error = move_by_headings(display, &mut selection, motion, n, &mut WalkBudget::new());
    let mark = match error {
        Ok(()) => "",
        Err(HeadingError::BeforeFirst) => "!b",
        Err(HeadingError::TopLevel) => "!t",
    };
    format!("{}{mark}", selection.cursor)
}

/// Every case of the corpus: each motion goes where it went in Emacs.
#[test]
fn org_s_heading_motions_go_where_emacs_s_went_for_every_case_of_the_corpus() {
    let mut keys: Vec<&str> = Vec::new();
    let mut text = String::new();
    let mut display = None;
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in CORPUS.lines() {
        if let Some(list) = line.strip_prefix("keys ") {
            keys = list.split(',').collect();
        } else if let Some(doc) = line.strip_prefix("doc ") {
            text = doc.replace("\\n", "\n");
        } else if let Some(state) = line.strip_prefix("state ") {
            let runs: Vec<(usize, usize)> = state
                .split(' ')
                .skip(1)
                .filter(|run| !run.is_empty())
                .map(|run| {
                    let (start, end) = run.split_once('-').unwrap();
                    (start.parse().unwrap(), end.parse().unwrap())
                })
                .collect();
            display = Some((state.to_owned(), folded(&text, &runs)));
        } else if !line.starts_with(';') {
            let (state, display) = display.as_ref().expect("a state before the cases");
            let mut words = line.split(' ');
            let from: usize = words.next().unwrap().parse().unwrap();
            for (key, expected) in keys.iter().zip(words) {
                cases += 1;
                let got = result(display, key, from);
                if got != expected {
                    wrong.push(format!(
                        "{text:?} {state:?} {key} from {from}: {got}, Emacs {expected}"
                    ));
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {cases} cases differ:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(30)].join("\n")
    );
    assert!(cases > 40_000, "the corpus has {cases} cases");
}

/// A count step that reads past the budget leaves the cursor where the step before it left
/// it, and the budget says it ran out.
#[test]
fn a_step_past_the_budget_stops_where_the_one_before_it_left_the_cursor() {
    let filler = "text\n".repeat((crate::motion::MAX_COMMAND_WALK / 5) + 1);
    let text = format!("* A\n* B\n{filler}* C\n");
    let display = folded(&text, &[]);
    let mut selection = Selection::at(0);
    let mut budget = WalkBudget::new();
    let moved = move_by_headings(
        &display,
        &mut selection,
        HeadingMotion::NextVisible,
        2,
        &mut budget,
    );
    assert_eq!(moved, Ok(()));
    assert_eq!(selection.cursor, 4, "the first step, to `* B`");
    assert!(budget.is_spent());
    // With none done, it stays.
    let mut selection = Selection::at(4);
    let mut budget = WalkBudget::new();
    let _ = move_by_headings(
        &display,
        &mut selection,
        HeadingMotion::NextVisible,
        1,
        &mut budget,
    );
    assert_eq!(selection.cursor, 4);
    assert!(budget.is_spent());
}
