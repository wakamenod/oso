//! A hunk's lines' faces: the diff faces alone as before step 1d, a side's runs after the sign,
//! the diff face under text in no face until the side is whole, refined words over the runs, a
//! line that is not UTF-8, the sides each line takes, and a paint's runs matching the layout's.
//!
//! Must not depend on: `app`, `dispatch` or winit; these are pure functions' tests.

#![expect(
    clippy::single_range_in_vec_init,
    reason = "what one window shows, and one refined word, are what many of these check"
)]

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use oso_core::review::Side;
use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Highlights, OrgClass, OrgLooks};

use super::{LineRuns, Pieces, hunk_runs, number_at, numbered, pieces};
use crate::review::view::{Projected, project};
use crate::vcs::layout::{File, HunkColours, Section, View, lay_out_coloured, sections};
use crate::vcs::layout::{Head, Hunks};
use crate::vcs::patch::{self, Patch};
use crate::vcs::status;

fn of(line: &[u8], refined: &[Range<usize>], syntax: LineRuns<'_>) -> Pieces {
    let mut out = Vec::new();
    pieces(line, refined, syntax, &mut out);
    out
}

/// A side whose lines are `lines`, each a list of parts and their faces, projected whole or
/// in part.
fn side(lines: &[&[(&str, Option<Highlight>)]], done: bool) -> Projected {
    let mut text = String::new();
    let mut runs = Vec::new();
    for parts in lines {
        for (part, face) in *parts {
            text.push_str(part);
            runs.push((part.len(), *face));
        }
        text.push('\n');
        runs.push((1, None));
    }
    let mut highlights = Highlights::new(text.len());
    highlights.replace(0..text.len(), runs);
    let rope = Rope::from(text.as_str());
    let count = u32::try_from(lines.len()).unwrap();
    project(&rope, false, &highlights, 1..=count, done)
}

const KEYWORD: Option<Highlight> = Some(Highlight::Keyword);
const ADDED: Option<Highlight> = Some(Highlight::DiffAdded);
const REMOVED: Option<Highlight> = Some(Highlight::DiffRemoved);
const REFINED: Option<Highlight> = Some(Highlight::DiffRefineAdded);

#[test]
fn a_subject_s_last_number_alone_is_quiet() {
    for (subject, at) in [
        ("Add a table (#12)", 11),
        ("Revert \"Add (#12)\" (#345)", 18),
        ("日曜の表 (#7)", 12),
        ("Add a table (#12) again", 23),
        ("Add a table (#)", 15),
        ("Add a table (#1x)", 17),
        ("Add a table(#12)", 16),
        (" (#12)", 6),
        ("(#12)", 5),
        ("", 0),
    ] {
        assert_eq!(number_at(subject.as_bytes()), at, "{subject:?}");
    }
}

#[test]
fn with_no_runs_a_line_keeps_its_diff_face_and_its_refined_words() {
    assert_eq!(of(b"+let a = 1;", &[], None), [(0..11, ADDED)]);
    assert_eq!(of(b"-x", &[], None), [(0..2, REMOVED)]);
    assert_eq!(of(b" x", &[], None), [(0..2, None)]);
    assert_eq!(
        of(b"\\ No newline at end of file", &[], None),
        [(0..27, Some(Highlight::GitDetail))]
    );
    // Spans are from after the sign, as refinement gives them.
    assert_eq!(
        of(b"+let a = 1;", &[8..9], None),
        [(0..9, ADDED), (9..10, REFINED), (10..11, ADDED)]
    );
    assert_eq!(of(b"", &[], None), []);
}

#[test]
fn a_side_s_runs_follow_the_sign_and_its_plain_text_keeps_the_diff_face_until_whole() {
    let runs = [(3, KEYWORD), (7, None)];
    assert_eq!(
        of(b"+let a = 1;", &[], Some((&runs, false))),
        [(0..1, ADDED), (1..4, KEYWORD), (4..11, ADDED)]
    );
    assert_eq!(
        of(b"+let a = 1;", &[], Some((&runs, true))),
        [(0..1, ADDED), (1..4, KEYWORD), (4..11, None)]
    );
    // A context line has no diff face: its plain text is plain either way.
    assert_eq!(
        of(b" let a = 1;", &[], Some((&runs, false))),
        [(0..1, None), (1..4, KEYWORD), (4..11, None)]
    );
    // Runs short of the line end plain; runs past it are cut.
    assert_eq!(
        of(b"-let a", &[], Some((&[(3, KEYWORD)], true))),
        [(0..1, REMOVED), (1..4, KEYWORD), (4..6, None)]
    );
    assert_eq!(
        of(b"-let", &[], Some((&[(3, KEYWORD), (9, KEYWORD)], true))),
        [(0..1, REMOVED), (1..4, KEYWORD)]
    );
}

#[test]
fn refined_words_lie_over_the_side_s_runs() {
    let runs = [(3, KEYWORD), (7, None)];
    assert_eq!(
        of(b"+let a = 1;", &[1..2, 8..9], Some((&runs, true))),
        [
            (0..1, ADDED),
            (1..2, KEYWORD),
            (2..3, REFINED),
            (3..4, KEYWORD),
            (4..9, None),
            (9..10, REFINED),
            (10..11, None),
        ]
    );
    // One across a run's end.
    assert_eq!(
        of(b"+let a", &[1..4], Some((&runs, true))),
        [
            (0..1, ADDED),
            (1..2, KEYWORD),
            (2..5, REFINED),
            (5..6, None)
        ]
    );
}

/// A changed word of a Markdown file is as bold or italic as its text is, as in a review (ADR
/// 0354); one of code is as it was.
#[test]
fn a_refined_word_keeps_the_looks_of_the_file_s_markup() {
    let bold = OrgLooks {
        strong: true,
        ..OrgLooks::default()
    };
    let both = OrgLooks {
        emphasis: true,
        ..bold
    };
    let nested = Highlight::OrgNested {
        class: OrgClass::PlainEmphasis,
        around: bold,
    };
    let runs = [
        (1, KEYWORD),
        (2, Some(Highlight::Strong)),
        (1, Some(nested)),
    ];
    let within = |refined: fn(OrgLooks) -> Highlight| (Some(refined(bold)), Some(refined(both)));
    let (strong, nested) = within(Highlight::DiffRefineAddedIn);
    assert_eq!(
        of(b"+abcd", &[0..4], Some((&runs, true))),
        [
            (0..1, ADDED),
            (1..2, REFINED),
            (2..4, strong),
            (4..5, nested)
        ]
    );
    let (strong, nested) = within(Highlight::DiffRefineRemovedIn);
    assert_eq!(
        of(b"-abcd", &[1..4], Some((&runs, true))),
        [
            (0..1, REMOVED),
            (1..2, KEYWORD),
            (2..4, strong),
            (4..5, nested)
        ]
    );
}

#[test]
fn a_line_that_is_not_utf_8_takes_no_runs() {
    let runs = [(3, KEYWORD)];
    assert_eq!(of(b"+l\xffe", &[], Some((&runs, true))), [(0..4, ADDED)]);
}

#[test]
fn each_line_takes_the_side_it_shows_and_a_context_line_the_new_one() {
    let lines: Vec<Vec<u8>> = [
        &b" a\n"[..],
        b"-b\n",
        b"-c\n",
        b"+d\n",
        b"\\ No newline\n",
        b" e\n",
    ]
    .iter()
    .map(|line| line.to_vec())
    .collect();
    let numbers: Vec<_> = numbered(&lines).collect();
    assert_eq!(
        numbers,
        [
            Some((Side::New, 1)),
            Some((Side::Old, 2)),
            Some((Side::Old, 3)),
            Some((Side::New, 2)),
            None,
            Some((Side::New, 3)),
        ]
    );
}

const PATCH: &[u8] = b"diff --git a/src/a.rs b/src/a.rs
index 1111111..2222222 100644
--- a/src/a.rs
+++ b/src/a.rs
@@ -1,3 +1,3 @@
 fn main() {
-    let a = 1;
+    let a = 2;
 }
";

/// Colours with each side of the first hunk set by hand.
struct Given([Option<Projected>; 2]);

impl HunkColours for Given {
    fn sides(&self, _: Section, _: &File, _: &Arc<Patch>, hunk: usize) -> super::Sides<'_> {
        if hunk == 0 {
            [self.0[0].as_ref(), self.0[1].as_ref()]
        } else {
            [None, None]
        }
    }
}

fn laid_with(colours: &dyn HunkColours) -> (crate::vcs::layout::Laid, Arc<Patch>) {
    let status = status::parse(b"1 .M N... 100644 100644 100644 aaaa bbbb src/a.rs\0");
    let sections = sections(&status, &HashMap::new(), &HashMap::new(), &|_| false);
    let mut patch = patch::parse(PATCH, false);
    patch.refine();
    let patch = Arc::new(patch);
    let hunks = HashMap::from([(
        (Section::Unstaged, b"src/a.rs".to_vec()),
        Hunks::Patch(Arc::clone(&patch)),
    )]);
    let mut view = View::default();
    view.open_file(Section::Unstaged, b"src/a.rs".to_vec());
    let laid = lay_out_coloured(&Head::default(), &[], sections, &hunks, &view, colours);
    (laid, patch)
}

#[test]
fn a_layout_takes_the_sides_runs_and_a_paint_writes_the_same_runs() {
    let old = side(
        &[
            &[("fn", KEYWORD), (" main() {", None)],
            &[("    ", None), ("let", KEYWORD), (" a = 1;", None)],
            &[("}", None)],
        ],
        true,
    );
    let new = side(
        &[
            &[("fn", KEYWORD), (" main() {", None)],
            &[("    ", None), ("let", KEYWORD), (" a = 2;", None)],
            &[("}", None)],
        ],
        true,
    );
    let (plain, patch) = laid_with(&());
    let (coloured, _) = laid_with(&Given([Some(old.clone()), Some(new.clone())]));
    assert_eq!(
        plain.text.text().to_string(),
        coloured.text.text().to_string()
    );
    let text = coloured.text.text().to_string();
    let at = |needle: &str| text.find(needle).unwrap();
    let highlights = &coloured.highlights;
    let fn_at = at(" fn main");
    assert_eq!(highlights.at(fn_at + 1), Some(Highlight::Keyword));
    let removed = at("-    let a = 1;");
    assert_eq!(highlights.at(removed), Some(Highlight::DiffRemoved));
    assert_eq!(highlights.at(removed + 5), Some(Highlight::Keyword));
    assert_eq!(highlights.at(removed + 9), None, "plain once whole");
    let added = at("+    let a = 2;");
    assert_eq!(highlights.at(added), Some(Highlight::DiffAdded));
    assert_eq!(highlights.at(added + 5), Some(Highlight::Keyword));
    // The refined word keeps its band's face over the runs.
    assert_eq!(highlights.at(added + 13), Some(Highlight::DiffRefineAdded));
    assert_eq!(
        highlights.at(removed + 13),
        Some(Highlight::DiffRefineRemoved)
    );
    // Without runs the lines are as they always were.
    let plain_highlights = &plain.highlights;
    assert_eq!(plain_highlights.at(fn_at + 1), None);
    assert_eq!(plain_highlights.at(added + 5), Some(Highlight::DiffAdded));
    // A paint of the plain text over the hunk's span gives the coloured text's highlights.
    let span = coloured.built.hunk_spans[&(Section::Unstaged, 0, 0)].clone();
    assert_eq!(span.start, at(" fn main"));
    assert_eq!(span.end, at("}\n") + 2);
    let runs = hunk_runs(&patch.hunks[0], [Some(&old), Some(&new)]);
    assert_eq!(runs.iter().map(|(len, _)| len).sum::<usize>(), span.len());
    let mut painted = plain.highlights.clone();
    painted.replace(span.clone(), runs);
    let all = 0..text.len();
    assert_eq!(
        painted.runs(all.clone()).collect::<Vec<_>>(),
        coloured.highlights.runs(all).collect::<Vec<_>>()
    );
}
