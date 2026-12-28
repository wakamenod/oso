//! Tests that `TAB` on a plain list item here folds what Org 9.8 folds: every case of
//! `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for synthetic documents.
//!
//! Must not depend on: `buffer`, `display_map` or the editor; a fold is a range here, and a
//! refold keeps and replaces ranges as `DisplayMap::refold` does.

use std::ops::Range;

use super::super::{Startup, Visibility};
use super::*;
use crate::test_time::within;

const CORPUS: &str = include_str!("corpus.txt");

/// What Org says after it shows an item under an archived heading, spaces written `_`.
const ARCHIVED: &str =
    "Subtree_is_archived_and_stays_closed.__Use_‘C-c_C-<tab>’_to_cycle_it_anyway.";

/// A document's folds, of every kind, as a buffer holds them, and the state Org's last `TAB`
/// left.
struct State<'a> {
    rope: &'a Rope,
    outline: &'a Outline,
    folds: Vec<Range<usize>>,
    last: Option<Cycle>,
}

impl<'a> State<'a> {
    /// The document as `corpus.el`'s state `name` folds it.
    fn new(rope: &'a Rope, outline: &'a Outline, name: &str) -> Self {
        let mut state = Self {
            rope,
            outline,
            folds: Vec::new(),
            last: None,
        };
        if name == "open" {
            state.folds = Startup::read(rope, outline, Visibility::Contents).folds(rope, outline);
        } else if let Some(at) = name.strip_prefix("child:") {
            state.tabs(at.parse().expect("an offset"), 1);
        }
        state
    }

    /// `count` `TAB`s in a row at `at`, and what the last said.
    fn tabs(&mut self, at: usize, count: usize) -> String {
        let mut said = String::new();
        for tab in 0..count {
            let hidden = Hidden::of(self.outline, self.folds.iter().cloned());
            let after_children = tab > 0 && self.last == Some(Cycle::Children);
            let Some(cycled) = cycle_item(self.rope, self.outline, at, &hidden, after_children)
            else {
                return "not an item".to_owned();
            };
            let range = cycled.range;
            self.folds.retain(|fold| {
                !(range.start <= fold.start && fold.end <= range.end) || hidden.other.contains(fold)
            });
            self.folds.extend(cycled.folds);
            self.last = cycled.cycle;
            said = match cycled.cycle {
                None => "EMPTY_ENTRY",
                Some(Cycle::Folded) => "FOLDED",
                Some(Cycle::Children) => "CHILDREN",
                Some(Cycle::Subtree) if cycled.children_skipped => "SUBTREE_(NO_CHILDREN)",
                Some(Cycle::Subtree) => "SUBTREE",
            }
            .to_owned();
            // Org's cycle hook says so under an archived heading.
            let index = self
                .outline
                .headings
                .partition_point(|heading| heading.line.start <= at);
            let archived = index
                .checked_sub(1)
                .is_some_and(|index| self.outline.headings[index].archived);
            if archived && matches!(cycled.cycle, Some(Cycle::Children | Cycle::Subtree)) {
                said = ARCHIVED.to_owned();
            }
        }
        said
    }

    /// What hides, as the corpus prints it: runs of hidden text, `START-END`, or `-`.
    fn runs(&self) -> String {
        let mut spans = self.folds.clone();
        spans.sort_by_key(|fold| fold.start);
        let mut runs: Vec<Range<usize>> = Vec::new();
        for span in spans.into_iter().filter(|span| !span.is_empty()) {
            match runs.last_mut() {
                Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
                _ => runs.push(span),
            }
        }
        if runs.is_empty() {
            return "-".to_owned();
        }
        runs.iter()
            .map(|run| format!("{}-{}", run.start, run.end))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Every case of the corpus: what one, two and three `TAB`s on an item hide here, and what
/// the last says, is what they did in Emacs.
#[test]
fn tab_on_an_item_folds_what_emacs_folded_for_every_case_of_the_corpus() {
    let mut doc: Option<(String, Rope, Outline)> = None;
    let mut state = String::new();
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "doc" {
            let text = rest.replace("\\n", "\n").replace("\\t", "\t");
            let rope = Rope::from(text.as_str());
            let outline = Outline::new(&rope);
            doc = Some((text, rope, outline));
            continue;
        }
        let (text, rope, outline) = doc.as_ref().expect("a doc line first");
        if word == "state" {
            let (name, runs) = rest.split_once(' ').expect("a state's name and runs");
            assert_eq!(
                State::new(rope, outline, name).runs(),
                runs,
                "state {name} of {text:?}"
            );
            state = name.to_owned();
            continue;
        }
        let at: usize = word.parse().expect("an offset");
        let middle = at + (rope.line_end(rope.offset_to_point(at).row) - at) / 2;
        let runs = [(at, 1), (at, 2), (at, 3), (middle, 1)];
        for ((place, count), want) in runs.into_iter().zip(rest.split('|')) {
            let mut after = State::new(rope, outline, &state);
            let said = after.tabs(place, count);
            let got = format!("{said} {}", after.runs());
            cases += 1;
            if got != want {
                wrong.push(format!(
                    "{text:?} {state} at {place} x{count}: want {want}, got {got}"
                ));
            }
        }
    }
    assert!(cases > 2000, "only {cases} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} cases differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(12)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// A list of 100,000 items under one heading: `TAB` on its first item reads the list once and
/// shows it, folding each child; on its last it reads the list from there up. About a second
/// for the three in a debug build run alone (ADR 0228, step 10f, has the release times); the
/// bounds are far over that and still fail a cost that grows with the square.
#[test]
fn a_hundred_thousand_items_cost_little_for_each_tab() {
    let mut text = String::from("* top\n- first\n");
    for index in 0..100_000 {
        text.push_str(&format!("  - item {index}\n    body\n"));
    }
    let rope = Rope::from(text.as_str());
    let outline = Outline::new(&rope);
    let first = text.find("- first").unwrap();
    let last = text.rfind("  - item").unwrap();
    let limit = std::time::Duration::from_secs(5);
    within(limit, "two tabs on the first item", || {
        let folded =
            cycle_item(&rope, &outline, first, &Hidden::default(), false).expect("an item");
        assert_eq!(folded.cycle, Some(Cycle::Folded));
        let hidden = Hidden {
            outline: folded.folds,
            other: Vec::new(),
        };
        let children = cycle_item(&rope, &outline, first, &hidden, false).expect("an item");
        assert_eq!(children.cycle, Some(Cycle::Children));
        assert_eq!(children.folds.len(), 100_000);
    });
    within(limit, "a tab on the last item", || {
        let folded = cycle_item(&rope, &outline, last, &Hidden::default(), false).expect("an item");
        assert_eq!(folded.cycle, Some(Cycle::Folded));
    });
}

/// A list of 2,000 items, each under the one before, 2 MB with its indentation: `TAB` on the
/// first costs about the text's length, folding its one child.
#[test]
fn a_list_nested_two_thousand_deep_costs_little() {
    let mut text = String::from("* top\n");
    for depth in 0..2_000 {
        text.push_str(&format!("{}- item\n", " ".repeat(depth)));
    }
    let rope = Rope::from(text.as_str());
    let outline = Outline::new(&rope);
    let limit = std::time::Duration::from_secs(5);
    within(limit, "two tabs on the first item", || {
        let folded = cycle_item(&rope, &outline, 6, &Hidden::default(), false).expect("an item");
        assert_eq!(folded.cycle, Some(Cycle::Folded));
        let hidden = Hidden {
            outline: folded.folds,
            other: Vec::new(),
        };
        let children = cycle_item(&rope, &outline, 6, &hidden, false).expect("an item");
        assert_eq!(children.cycle, Some(Cycle::Children));
        assert_eq!(
            children.folds.len(),
            1,
            "one child, its own children inside its fold"
        );
    });
}
