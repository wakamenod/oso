//! A status's hunks' colours on its thread: what opens and never opens, the newest on screen
//! first and the cap, work dropped off screen, a report's runs in a paint and in the next
//! text, a hunk read again keeping its runs, failures, turning highlighting off, the budget,
//! and a look at another text.
//!
//! Must not depend on: threads or the syntax worker; a stand-in highlighter records what is
//! asked, and reports are given by hand.

#![expect(
    clippy::single_range_in_vec_init,
    reason = "what one window shows, and one refined word, are what many of these check"
)]

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

use oso_core::buffer::Verdict;
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Highlights};
use oso_syntax::{Failure, Language, Outcome, Refused, Report};

use super::{Colour, Colours, MAX_OPEN};
use crate::review::view::Highlighter;
use crate::vcs::layout::{Head, Hunks, Laid, Row, Section, View, lay_out_coloured, sections};
use crate::vcs::patch;
use crate::vcs::status;

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Open {
        key: u64,
        language: Language,
        verdict: Verdict,
        text: String,
        shown: Vec<Range<usize>>,
    },
    Show(u64, Vec<Range<usize>>),
    Close(u64),
}

#[derive(Clone, Default)]
struct Recorder {
    calls: Arc<Mutex<Vec<Call>>>,
    /// Opens past this many open at once are refused as full.
    room: Option<usize>,
}

impl Recorder {
    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    /// What is open now: each key and its text.
    fn opened(&self) -> Vec<(u64, String)> {
        let mut opened: Vec<(u64, String)> = Vec::new();
        for call in self.calls() {
            match call {
                Call::Open { key, text, .. } => opened.push((key, text)),
                Call::Close(key) => opened.retain(|(open, _)| *open != key),
                Call::Show(..) => {}
            }
        }
        opened
    }

    fn key_of(&self, text: &str) -> u64 {
        let opened = self.opened();
        let found = opened.iter().find(|(_, of)| of == text);
        found
            .unwrap_or_else(|| panic!("{text:?} not open in {opened:?}"))
            .0
    }
}

impl Highlighter for Recorder {
    fn open(
        &self,
        key: u64,
        language: Language,
        verdict: Verdict,
        text: Rope,
        shown: Vec<Range<usize>>,
    ) -> Result<(), Refused> {
        if self.room.is_some_and(|room| self.opened().len() >= room) {
            return Err(Refused::Full);
        }
        self.calls.lock().unwrap().push(Call::Open {
            key,
            language,
            verdict,
            text: text.to_string(),
            shown,
        });
        Ok(())
    }

    fn show(&self, key: u64, shown: Vec<Range<usize>>) {
        self.calls.lock().unwrap().push(Call::Show(key, shown));
    }

    fn close(&self, key: u64) {
        self.calls.lock().unwrap().push(Call::Close(key));
    }
}

/// A patch of `path` with a hunk for each of `bodies`, each changing one line between context.
fn patch_of(path: &str, bodies: &[(&str, &str)]) -> Vec<u8> {
    let mut out = format!(
        "diff --git a/{path} b/{path}\nindex 1111111..2222222 100644\n--- a/{path}\n+++ b/{path}\n"
    );
    for (index, (old, new)) in bodies.iter().enumerate() {
        let at = 1 + index * 20;
        out.push_str(&format!(
            "@@ -{at},3 +{at},3 @@\n fn f{index}() {{\n-{old}\n+{new}\n }}\n"
        ));
    }
    out.into_bytes()
}

const TOP: &str = "/p";

/// A status thread's colours, a stand-in highlighter, and the texts laid out.
struct Status {
    colours: Colours,
    recorder: Recorder,
    generation: u64,
    laid: Option<Laid>,
}

impl Status {
    fn new(recorder: Recorder) -> Status {
        let mut colours = Colours::default();
        let highlighter = Box::new(recorder.clone()) as Box<dyn Highlighter>;
        colours.take_all([Colour::Highlighter(Some(highlighter))], Path::new(TOP));
        Status {
            colours,
            recorder,
            generation: 0,
            laid: None,
        }
    }

    /// Lays out `files`, each a path and its patch's bytes, open in the unstaged section, as
    /// the thread does, read again each time.
    fn lay(&mut self, files: &[(&str, Vec<u8>)]) {
        let mut listing = Vec::new();
        for (path, _) in files {
            listing.extend_from_slice(b"1 .M N... 100644 100644 100644 aaaa bbbb ");
            listing.extend_from_slice(path.as_bytes());
            listing.push(0);
        }
        let status = status::parse(&listing);
        let sections = sections(&status, &HashMap::new(), &HashMap::new(), &|_| false);
        let mut view = View::default();
        let mut hunks = HashMap::new();
        for (path, bytes) in files {
            let mut patch = patch::parse(bytes, false);
            patch.refine();
            hunks.insert(
                (Section::Unstaged, path.as_bytes().to_vec()),
                Hunks::Patch(Arc::new(patch)),
            );
            view.open_file(Section::Unstaged, path.as_bytes().to_vec());
        }
        let patches = hunks.values().filter_map(|hunks| match hunks {
            Hunks::Patch(patch) => Some(patch),
            _ => None,
        });
        self.colours.patches(patches);
        let laid = lay_out_coloured(
            &Head::default(),
            &[],
            sections,
            &hunks,
            &view,
            &self.colours,
        );
        self.generation += 1;
        let built = Arc::clone(&laid.built);
        self.colours
            .laid(built, laid.highlights.clone(), self.generation);
        self.colours.schedule();
        self.laid = Some(laid);
    }

    /// The lines of the text the `hunk`th hunk of the `file`th file shows, its header too.
    fn lines_of(&self, file: usize, hunk: usize) -> Range<usize> {
        let rows = &self.laid.as_ref().unwrap().built.rows;
        let of = |row: &Row| match row {
            Row::Hunk {
                file: f, hunk: h, ..
            }
            | Row::Line {
                file: f, hunk: h, ..
            } => *f == file && *h == hunk,
            _ => false,
        };
        let first = rows.iter().position(of).unwrap();
        let last = rows.iter().rposition(of).unwrap();
        first..last + 1
    }

    /// Windows show `lines` of the last text.
    fn show(&mut self, lines: Vec<Range<usize>>) {
        let generation = self.generation;
        self.tell(Colour::Shown { generation, lines });
    }

    fn tell(&mut self, colour: Colour) {
        self.colours.take_all([colour], Path::new(TOP));
        self.colours.schedule();
    }

    /// Reports `key`'s text highlighted, each `fn` a keyword.
    fn report(&mut self, key: u64, text: &str, done: bool, stamp: u64) {
        let mut highlights = Highlights::new(text.len());
        let runs: Vec<(usize, Option<Highlight>)> = text
            .split_inclusive('\n')
            .flat_map(|line| match line.strip_prefix("fn") {
                Some(rest) => vec![(2, Some(Highlight::Keyword)), (rest.len(), None)],
                None => vec![(line.len(), None)],
            })
            .collect();
        highlights.replace(0..text.len(), runs);
        self.tell(Colour::Syntax(Report {
            buffer: key,
            epoch: 0,
            stamp,
            revision: 0,
            outcome: Outcome::Highlights(highlights),
            done,
            defuns: None,
        }));
    }

    fn text(&self) -> String {
        self.laid.as_ref().unwrap().text.text().to_string()
    }
}

const OLD_0: &str = "fn f0() {\n    let a = 1;\n}\n";
const NEW_0: &str = "fn f0() {\n    let a = 2;\n}\n";

#[test]
fn only_hunks_with_lines_on_screen_open_each_side_as_its_own_lines() {
    let mut status = Status::new(Recorder::default());
    let patch = patch_of(
        "src/a.rs",
        &[("    let a = 1;", "    let a = 2;"), ("b", "c")],
    );
    status.lay(&[("src/a.rs", patch)]);
    assert!(status.recorder.calls().is_empty(), "nothing shows yet");
    // Only the first hunk's lines show.
    let lines = status.lines_of(0, 0);
    status.show(vec![lines]);
    let calls = status.recorder.calls();
    let opens: Vec<_> = calls
        .iter()
        .map(|call| match call {
            Call::Open {
                language,
                verdict,
                text,
                shown,
                ..
            } => (*language, *verdict, text.clone(), shown.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(
        opens,
        [
            (Language::Rust, Verdict::Ordinary, OLD_0.into(), vec![0..26]),
            (Language::Rust, Verdict::Ordinary, NEW_0.into(), vec![0..26]),
        ]
    );
    // A look past the text's last line still finds the hunks before it.
    let lines = status.lines_of(0, 0);
    status.show(vec![lines.start..status.text().lines().count() + 2]);
    assert_eq!(status.recorder.opened().len(), 4, "both hunks' sides");
    // A header alone on screen opens nothing.
    let header = status.lines_of(0, 1).start;
    status.show(vec![header..header + 1]);
    assert!(
        status.recorder.opened().is_empty(),
        "the first closed, the second not shown"
    );
}

#[test]
fn a_secret_name_a_secret_old_name_and_a_file_in_no_language_never_open() {
    let mut status = Status::new(Recorder::default());
    let env = patch_of(".env", &[("A=1", "A=2")]);
    let text = patch_of("notes.unknown-kind", &[("a", "b")]);
    status.lay(&[(".env", env), ("notes.unknown-kind", text)]);
    let all = 0..status.text().lines().count();
    status.show(vec![all]);
    assert!(
        status.recorder.calls().is_empty(),
        "{:?}",
        status.recorder.calls()
    );
}

#[test]
fn the_newest_on_screen_opens_first_within_the_cap_and_work_off_screen_is_dropped() {
    let bodies: Vec<(String, String)> = (0..6)
        .map(|n| (format!("old{n}"), format!("new{n}")))
        .collect();
    let bodies: Vec<(&str, &str)> = bodies
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let mut status = Status::new(Recorder::default());
    status.lay(&[("src/a.rs", patch_of("src/a.rs", &bodies))]);
    let first = status.lines_of(0, 0);
    status.show(vec![first.clone()]);
    assert_eq!(status.recorder.opened().len(), 2);
    // More hunks come on screen: the new ones go first, and no more than the cap open.
    let all = first.start..status.lines_of(0, 5).end;
    status.show(vec![all]);
    assert_eq!(status.colours.open_count(), MAX_OPEN);
    let opened = status.recorder.opened();
    assert!(
        opened.iter().any(|(_, text)| text.contains("old0")),
        "kept open"
    );
    assert!(
        !opened.iter().any(|(_, text)| text.contains("old5")),
        "{opened:?}"
    );
    // Scrolled to the last hunk: the others close before they are done.
    let last = status.lines_of(0, 5);
    status.show(vec![last]);
    let opened = status.recorder.opened();
    assert_eq!(opened.len(), 2, "{opened:?}");
    assert!(opened.iter().all(|(_, text)| text.contains("5")));
}

#[test]
fn a_report_s_runs_paint_the_hunk_and_the_next_text_keeps_them() {
    let mut status = Status::new(Recorder::default());
    let patch = patch_of("src/a.rs", &[("    let a = 1;", "    let a = 2;")]);
    status.lay(&[("src/a.rs", patch.clone())]);
    status.show(vec![status.lines_of(0, 0)]);
    assert!(status.colours.paint().is_none(), "nothing changed");
    let (old, new) = (status.recorder.key_of(OLD_0), status.recorder.key_of(NEW_0));
    status.report(new, NEW_0, true, 1);
    let (generation, painted) = status.colours.paint().expect("a paint");
    assert_eq!(generation, status.generation);
    let text = status.text();
    let fn_at = text.find(" fn f0").unwrap() + 1;
    assert_eq!(
        painted.at(fn_at),
        Some(Highlight::Keyword),
        "a context line takes the new side"
    );
    let added = text.find("+    let").unwrap();
    assert_eq!(painted.at(added), Some(Highlight::DiffAdded), "its sign");
    assert_eq!(painted.at(added + 5), None, "plain: the side is whole");
    let removed = text.find("-    let").unwrap();
    assert_eq!(
        painted.at(removed + 5),
        Some(Highlight::DiffRemoved),
        "the old side waits"
    );
    // The new side's document closed once done; the old one is still open.
    assert_eq!(status.recorder.opened().len(), 1);
    // A report of a key no longer open changes nothing.
    status.report(new, NEW_0, true, 2);
    assert!(status.colours.paint().is_none());
    // The status read again, its patch anew: the hunk keeps its runs in the new text, and its
    // new side opens nothing.
    status.lay(&[("src/a.rs", patch)]);
    let highlights = &status.laid.as_ref().unwrap().highlights;
    assert_eq!(highlights.at(fn_at), Some(Highlight::Keyword));
    status.show(vec![status.lines_of(0, 0)]);
    let opens = (status.recorder.calls().iter())
        .filter(|call| matches!(call, Call::Open { .. }))
        .count();
    assert_eq!(opens, 2, "no side opened again");
    let _ = old;
}

#[test]
fn a_partial_report_projects_only_the_lines_on_screen() {
    let mut status = Status::new(Recorder::default());
    let patch = patch_of("src/a.rs", &[("    let a = 1;", "    let a = 2;")]);
    status.lay(&[("src/a.rs", patch)]);
    // Only the hunk's last line shows: the closing brace, the new side's third line.
    let lines = status.lines_of(0, 0);
    status.show(vec![lines.end - 1..lines.end]);
    let new = status.recorder.key_of(NEW_0);
    status.report(new, NEW_0, false, 1);
    let (_, painted) = status.colours.paint().expect("a paint");
    let text = status.text();
    let fn_at = text.find(" fn f0").unwrap() + 1;
    assert_eq!(painted.at(fn_at), None, "not on screen: not projected");
    assert_eq!(status.recorder.opened().len(), 2, "still open");
}

#[test]
fn a_hunk_no_longer_in_the_text_closes_and_a_failed_side_stays_in_its_diff_faces() {
    let mut status = Status::new(Recorder::default());
    let patch = patch_of("src/a.rs", &[("    let a = 1;", "    let a = 2;")]);
    status.lay(&[("src/a.rs", patch.clone())]);
    status.show(vec![status.lines_of(0, 0)]);
    let new = status.recorder.key_of(NEW_0);
    status.tell(Colour::Syntax(Report {
        buffer: new,
        epoch: 0,
        stamp: 1,
        revision: 0,
        outcome: Outcome::Failed(Failure::TooSlow),
        done: false,
        defuns: None,
    }));
    assert_eq!(status.recorder.opened().len(), 1, "the failed one closed");
    status.show(vec![]);
    status.show(vec![status.lines_of(0, 0)]);
    let opened = status.recorder.opened();
    assert_eq!(opened.len(), 1, "never opened again: {opened:?}");
    assert_eq!(opened[0].1, OLD_0);
    // Another change: the hunk goes, and its document with it.
    status.lay(&[("src/a.rs", patch_of("src/a.rs", &[("x", "y")]))]);
    assert!(status.recorder.opened().is_empty());
}

#[test]
fn turning_highlighting_off_closes_everything_and_paints_the_diff_faces_back() {
    let mut status = Status::new(Recorder::default());
    let patch = patch_of("src/a.rs", &[("    let a = 1;", "    let a = 2;")]);
    status.lay(&[("src/a.rs", patch)]);
    status.show(vec![status.lines_of(0, 0)]);
    let new = status.recorder.key_of(NEW_0);
    status.report(new, NEW_0, true, 1);
    assert!(status.colours.paint().is_some());
    status.tell(Colour::Highlighter(None));
    assert!(status.recorder.opened().is_empty());
    let (_, painted) = status.colours.paint().expect("a paint");
    let text = status.text();
    let fn_at = text.find(" fn f0").unwrap() + 1;
    assert_eq!(painted.at(fn_at), None);
    let added = text.find("+    let").unwrap();
    assert_eq!(painted.at(added + 5), Some(Highlight::DiffAdded));
}

#[test]
fn past_the_budget_the_hunks_seen_longest_ago_lose_their_runs() {
    let mut status = Status::new(Recorder::default());
    let patch = patch_of(
        "src/a.rs",
        &[("let a = 1;", "let a = 2;"), ("let b = 1;", "let b = 2;")],
    );
    status.lay(&[("src/a.rs", patch)]);
    status.colours.set_budget(12);
    let first_new = "fn f0() {\nlet a = 2;\n}\n";
    let second_new = "fn f1() {\nlet b = 2;\n}\n";
    status.show(vec![status.lines_of(0, 0)]);
    let key = status.recorder.key_of(first_new);
    status.report(key, first_new, true, 1);
    let text = status.text();
    let first_fn = text.find(" fn f0").unwrap() + 1;
    let second_fn = text.find(" fn f1").unwrap() + 1;
    let (_, painted) = status.colours.paint().unwrap();
    assert_eq!(painted.at(first_fn), Some(Highlight::Keyword));
    status.show(vec![status.lines_of(0, 1)]);
    let key = status.recorder.key_of(second_new);
    status.report(key, second_new, true, 2);
    let (_, painted) = status.colours.paint().unwrap();
    assert_eq!(painted.at(second_fn), Some(Highlight::Keyword));
    assert_eq!(painted.at(first_fn), None, "the first gave its room");
}

#[test]
fn a_look_at_another_text_is_dropped_and_a_full_schedule_waits() {
    let recorder = Recorder {
        room: Some(1),
        ..Recorder::default()
    };
    let mut status = Status::new(recorder);
    let patch = patch_of("src/a.rs", &[("    let a = 1;", "    let a = 2;")]);
    status.lay(&[("src/a.rs", patch)]);
    let lines = status.lines_of(0, 0);
    status.tell(Colour::Shown {
        generation: status.generation + 1,
        lines: vec![lines.clone()],
    });
    assert!(status.recorder.calls().is_empty());
    status.show(vec![lines]);
    assert_eq!(status.recorder.opened().len(), 1, "full after one");
    let old = status.recorder.key_of(OLD_0);
    status.report(old, OLD_0, true, 1);
    // A done document makes room: the next look opens the other side.
    status.colours.schedule();
    assert_eq!(status.recorder.opened().len(), 1);
    assert_eq!(status.recorder.opened()[0].1, NEW_0);
}
