//! Tests that what Org's reveal shows here is what Org 9.8 shows: every case of `corpus.txt`,
//! which `corpus.el` printed from `emacs -Q --batch` for synthetic documents.
//!
//! Must not depend on: `buffer`, `display_map` or the editor; a fold is a range here, and a
//! refold keeps and replaces ranges as `DisplayMap::refold` does.

use std::ops::Range;

use super::super::{Container, Visibility, cycle, global_folds};
use super::*;
use crate::org::Startup;

const CORPUS: &str = include_str!("corpus.txt");

/// The folds of every kind that `corpus.el`'s state `name` gives a document of `rope`, whose
/// outline is `outline`, for the editor's tests of the same states.
pub(crate) fn state_folds(rope: &Rope, outline: &Outline, name: &str) -> Vec<Range<usize>> {
    State::new(rope, outline, name).folds
}

/// A document's folds, of every kind, as a buffer holds them.
struct State<'a> {
    rope: &'a Rope,
    outline: &'a Outline,
    folds: Vec<Range<usize>>,
}

impl<'a> State<'a> {
    /// The document as `corpus.el`'s state `name` folds it: `open` as Org opens it, `overview`
    /// as `S-TAB` once with every drawer folded, and an offset as that, then `TAB` on the
    /// heading there.
    fn new(rope: &'a Rope, outline: &'a Outline, name: &str) -> Self {
        let mut state = Self {
            rope,
            outline,
            folds: Vec::new(),
        };
        if name == "open" {
            state.folds = Startup::read(rope, outline, Visibility::Contents).folds(rope, outline);
            return state;
        }
        state.folds = global_folds(rope, outline, Visibility::Overview);
        for drawer in outline.drawers.iter().map(Container::fold) {
            if !state.folds.contains(&drawer) {
                state.folds.push(drawer);
            }
        }
        if let Ok(at) = name.parse::<usize>() {
            let index = outline
                .headings
                .iter()
                .position(|heading| heading.line.start == at)
                .expect("a heading at the offset");
            let hidden = state.hidden();
            let cycled = cycle(rope, outline, index, &hidden, false, false).expect("a heading");
            state.refold(
                cycled.range,
                |fold| hidden.other.contains(fold),
                cycled.folds,
            );
        }
        state
    }

    fn hidden(&self) -> Hidden {
        Hidden::of(self.outline, self.folds.iter().cloned())
    }

    /// Folds `range` again as the editor's refold does: the folds inside it go unless `keep`
    /// keeps them, and `folds` come.
    fn refold(
        &mut self,
        range: Range<usize>,
        keep: impl Fn(&Range<usize>) -> bool,
        folds: Vec<Range<usize>>,
    ) {
        self.folds
            .retain(|fold| !(range.start <= fold.start && fold.end <= range.end) || keep(fold));
        self.folds.extend(folds);
    }

    /// Shows `detail` around `at`, as the editor applies it.
    fn show(&mut self, at: usize, detail: Detail) {
        let hidden = self.hidden();
        let shown = show_context(self.rope, self.outline, &hidden, at, detail);
        self.refold(
            shown.range,
            |fold| hidden.other.contains(fold) && !shown.opened.contains(fold),
            shown.folds,
        );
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

const DETAILS: [Detail; 3] = [Detail::Local, Detail::Ancestors, Detail::Lineage];

/// Every case of the corpus: what each detail shows here at each place is what Org showed, and
/// a search ending in a fold shows what `lineage` shows.
#[test]
fn org_shows_the_context_emacs_showed_for_every_case_of_the_corpus() {
    let mut doc: Option<(String, Rope, Outline)> = None;
    let mut state = String::new();
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "doc" {
            let text = rest.replace("\\n", "\n");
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
        if word == "isearch" {
            // `isearch STATE FROM STRING AT RUNS`, and `LINEAGE RUNS` where a match that starts
            // on text that shows opened nothing, which is the search's own rule (ADR 0229, 6).
            let fields: Vec<&str> = rest.splitn(5, ' ').collect();
            let (runs, lineage) = match fields[4].split_once(" LINEAGE ") {
                Some((runs, lineage)) => (runs, Some(lineage)),
                None => (fields[4], None),
            };
            let at: usize = fields[3].parse().expect("an offset");
            let mut after = State::new(rope, outline, fields[0]);
            after.show(at, Detail::Lineage);
            cases += 1;
            if after.runs() != lineage.unwrap_or(runs) {
                wrong.push(format!("isearch {rest}: got {}", after.runs()));
            }
            continue;
        }
        let at: usize = word.parse().expect("an offset");
        for (detail, runs) in DETAILS.into_iter().zip(rest.split('|')) {
            let mut after = State::new(rope, outline, &state);
            after.show(at, detail);
            cases += 1;
            if after.runs() != runs {
                wrong.push(format!(
                    "{text:?} {state} at {at} {detail:?}: want {runs}, got {}",
                    after.runs()
                ));
            }
        }
    }
    assert!(cases > 6000, "only {cases} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} cases differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// Showing changes only the folds over what shows, and nothing where all shows.
#[test]
fn nothing_hidden_changes_nothing() {
    let rope = Rope::from("* A\nbody\n** A1\nx\n");
    let outline = Outline::new(&rope);
    for detail in DETAILS {
        let shown = show_context(&rope, &outline, &Hidden::default(), 6, detail);
        assert!(shown.folds.is_empty() && shown.opened.is_empty());
        assert!(shown.range.is_empty(), "{detail:?}: {shown:?}");
    }
}
