//! Tests that Org's visibility here hides what Org 9.8 hides: every case of `corpus.txt`, which
//! `corpus.el` printed from `emacs -Q --batch` for synthetic documents, and what it costs on a
//! large one.
//!
//! Must not depend on: `buffer`, `display_map` or the editor; a fold is a range here, and a
//! refold keeps and replaces ranges as `DisplayMap::refold` does.

use std::ops::Range;

use super::*;
use crate::org::Outline;
use crate::rope::Rope;

const CORPUS: &str = include_str!("corpus.txt");

/// A document's folds, of every kind, as a buffer holds them.
struct State<'a> {
    rope: &'a Rope,
    outline: &'a Outline,
    folds: Vec<Range<usize>>,
}

impl State<'_> {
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

    /// `S-TAB` to `visibility`, which keeps the drawers' folds and, but for SHOW ALL, the
    /// blocks'.
    fn global(&mut self, visibility: Visibility) {
        let folds = global_folds(self.rope, self.outline, visibility);
        let (drawers, blocks) = (self.containers(false), self.containers(true));
        let len = self.rope.len();
        self.refold(
            0..len,
            |fold| {
                drawers.contains(fold)
                    || (visibility != Visibility::ShowAll && blocks.contains(fold))
            },
            folds,
        );
    }

    /// The folds of the drawers, or of the blocks.
    fn containers(&self, blocks: bool) -> Vec<Range<usize>> {
        let containers = if blocks {
            &self.outline.blocks
        } else {
            &self.outline.drawers
        };
        containers.iter().map(Container::fold).collect()
    }

    /// `TAB` on heading `index`, which keeps the drawers' and blocks' folds.
    fn cycle(&mut self, index: usize, after_children: bool) -> Option<Cycle> {
        let hidden = Hidden::of(self.outline, self.folds.iter().cloned());
        let cycled = cycle(
            self.rope,
            self.outline,
            index,
            &hidden,
            after_children,
            false,
        )
        .expect("a heading of the outline");
        self.refold(
            cycled.range,
            |fold| hidden.other.contains(fold),
            cycled.folds,
        );
        cycled.cycle
    }

    fn hides(&self, offset: usize) -> bool {
        self.folds.iter().any(|fold| fold.contains(&offset))
    }

    /// What hides, as the corpus prints it: runs of hidden text, `START-END`.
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
        runs.iter()
            .map(|run| format!("{}-{}", run.start, run.end))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// Every case of the corpus: what each command hides here is what it hid in Emacs.
#[test]
fn org_hides_what_emacs_hid_for_every_case_of_the_corpus() {
    let mut doc: Option<(String, Rope, Outline)> = None;
    let mut cases = 0;
    let mut wrong = Vec::new();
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
        let (key, expected) = match word {
            "tab" => {
                let mut words = rest.splitn(3, ' ');
                let heading = words.next().unwrap();
                let times = words.next().unwrap();
                (
                    format!("{word} {heading} {times}"),
                    words.next().unwrap_or(""),
                )
            }
            "tabc" => {
                let (heading, runs) = rest.split_once(' ').unwrap_or((rest, ""));
                (format!("{word} {heading}"), runs)
            }
            _ => (word.to_owned(), rest),
        };
        let Some(got) = run(word, rest, rope, outline) else {
            continue;
        };
        cases += 1;
        if got != expected {
            wrong.push(format!(
                "{text:?}\n  {key}: Emacs {expected:?}, here {got:?}"
            ));
        }
    }
    assert!(cases > 1500, "the corpus has {cases} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} cases differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// What the corpus line `word rest` hides here, for a document of `rope` with `outline`; `None`
/// for a case a cursor cannot make.
fn run(word: &str, rest: &str, rope: &Rope, outline: &Outline) -> Option<String> {
    let state = |folds| State {
        rope,
        outline,
        folds,
    };
    let heading_at = |start: usize| {
        outline
            .headings
            .iter()
            .position(|heading| heading.line.start == start)
            .expect("a heading at the corpus's offset")
    };
    let got = match word {
        "open" => {
            state(Startup::read(rope, outline, Visibility::Contents).folds(rope, outline)).runs()
        }
        "overview" | "contents" | "all" => {
            let mut state = state(Vec::new());
            let steps = [
                Visibility::Overview,
                Visibility::Contents,
                Visibility::ShowAll,
            ];
            let count = match word {
                "overview" => 1,
                "contents" => 2,
                _ => 3,
            };
            for visibility in &steps[..count] {
                state.global(*visibility);
            }
            state.runs()
        }
        "levels2" => {
            let mut state = state(Vec::new());
            state.global(Visibility::Levels(2));
            state.runs()
        }
        "tab" => {
            let mut words = rest.split(' ');
            let start: usize = words.next().unwrap().parse().unwrap();
            let times: usize = words.next().unwrap().parse().unwrap();
            let drawers = state(Vec::new()).containers(false);
            let mut state = state(drawers);
            let mut last = None;
            for _ in 0..times {
                last = state.cycle(heading_at(start), last == Some(Cycle::Children));
            }
            state.runs()
        }
        "tabc" => {
            let start: usize = rest.split(' ').next().unwrap().parse().unwrap();
            let mut state =
                state(Startup::read(rope, outline, Visibility::Contents).folds(rope, outline));
            // A cursor is never inside a fold, nor on a heading whose line a fold joins
            // to the one before.
            if state.hides(start) || (start > 0 && state.hides(start - 1)) {
                return None;
            }
            state.cycle(heading_at(start), false);
            state.runs()
        }
        startup => {
            let visibility = match startup.strip_prefix("startup-") {
                Some("overview") => Visibility::Overview,
                Some("content") => Visibility::Contents,
                Some("showall") => Visibility::ShowAll,
                Some("show2levels") => Visibility::Levels(2),
                Some("show3levels") => Visibility::Levels(3),
                Some("showeverything") => Visibility::ShowEverything,
                _ => panic!("an unknown corpus line: {word}"),
            };
            state(Startup::read(rope, outline, visibility).folds(rope, outline)).runs()
        }
    };
    Some(got)
}

#[test]
fn startup_words_override_one_another_in_order_and_others_are_passed_over() {
    let text = "#+STARTUP: content hideblocks\n#+STARTUP: show3levels nohidedrawers odd\n* A\n";
    let rope = Rope::from(text);
    let outline = Outline::new(&rope);
    assert_eq!(
        Startup::read(&rope, &outline, Visibility::ShowAll),
        Startup {
            visibility: Visibility::Levels(3),
            hide_blocks: true,
            hide_drawers: false,
        }
    );
    let none = Rope::from("* A\n");
    assert_eq!(
        Startup::read(&none, &Outline::new(&none), Visibility::Contents),
        Startup {
            visibility: Visibility::Contents,
            hide_blocks: false,
            hide_drawers: true,
        }
    );
}

/// 100,000 headings, in one top heading's subtree: the contents, the startup and `TAB` on the
/// top heading, which shows all its children's lines, each read the headings once or a few
/// times, so all of them together take well under a second in a debug build.
#[test]
fn a_hundred_thousand_headings_cost_little_for_each_command() {
    let mut text = String::from("* top\nbody\n");
    for index in 0..100_000 {
        text.push_str(&format!("** h{index}\nbody\n\n\n"));
    }
    let rope = Rope::from(text.as_str());
    let outline = Outline::new(&rope);
    let started = std::time::Instant::now();
    let contents = global_folds(&rope, &outline, Visibility::Contents);
    assert_eq!(contents.len(), 100_001);
    let open = Startup::read(&rope, &outline, Visibility::Overview).folds(&rope, &outline);
    assert_eq!(open.len(), 1);
    // From the overview, `TAB` on the top heading shows its children.
    let hidden = Hidden::of(&outline, open);
    let cycled = cycle(&rope, &outline, 0, &hidden, false, false).expect("the top heading");
    assert_eq!(cycled.cycle, Some(Cycle::Children));
    assert_eq!(cycled.folds.len(), 100_000);
    assert!(started.elapsed() < std::time::Duration::from_secs(2));
}
