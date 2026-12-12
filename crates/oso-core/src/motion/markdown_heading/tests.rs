//! Tests that Markdown's heading motions go where Org's go over the same outline, skip what is
//! not a heading, and stay within their budget.
//!
//! Must not depend on: `buffer`, `window` or `editor`.

use proptest::prelude::*;

use super::move_by_markdown_headings;
use crate::display_map::{DisplayMap, DisplaySnapshot, TabWidth};
use crate::motion::{HeadingError, HeadingMotion, WalkBudget, move_by_headings};
use crate::rope::Rope;
use crate::selection::Selection;

fn display(text: &str) -> DisplaySnapshot {
    DisplayMap::new(&Rope::from(text), TabWidth::default()).snapshot()
}

/// Where `motion` with `n` takes a cursor at `from` in `text`, and what it says.
fn go(text: &str, from: usize, motion: HeadingMotion, n: isize) -> (usize, Option<HeadingError>) {
    let mut selection = Selection::at(from);
    let mut budget = WalkBudget::new();
    let result = move_by_markdown_headings(&display(text), &mut selection, motion, n, &mut budget);
    assert!(!budget.is_spent());
    (selection.cursor, result.err())
}

const DOC: &str = "intro\n# A\ntext\n## B\n```\n# not\n```\n### C\n## D\n# E\n";

fn at(needle: &str) -> usize {
    DOC.find(needle).unwrap()
}

#[test]
fn next_and_previous_skip_a_hash_line_inside_fenced_code() {
    use HeadingMotion::NextVisible;
    assert_eq!(go(DOC, 0, NextVisible, 1), (at("# A"), None));
    assert_eq!(go(DOC, at("## B"), NextVisible, 1), (at("### C"), None));
    assert_eq!(go(DOC, at("### C"), NextVisible, -1), (at("## B"), None));
    assert_eq!(go(DOC, at("# E") + 2, NextVisible, 1), (DOC.len(), None));
    assert_eq!(go(DOC, at("# A") + 1, NextVisible, -1), (0, None));
    assert_eq!(go(DOC, 0, NextVisible, 3), (at("### C"), None));
    assert_eq!(go(DOC, at("ext"), NextVisible, 0), (at("text"), None));
}

#[test]
fn same_level_stops_at_the_parent_s_end() {
    use HeadingMotion::SameLevel;
    assert_eq!(go(DOC, at("## B"), SameLevel, 1), (at("## D"), None));
    assert_eq!(go(DOC, at("## D"), SameLevel, 1), (at("## D"), None));
    assert_eq!(go(DOC, at("## D"), SameLevel, -1), (at("## B"), None));
    assert_eq!(go(DOC, at("# A"), SameLevel, 1), (at("# E"), None));
    assert_eq!(go(DOC, at("not"), SameLevel, 1), (at("## D"), None));
    assert_eq!(go(DOC, 0, SameLevel, 1), (at("# A"), None));
    assert_eq!(go(DOC, 2, SameLevel, -1), (0, None));
}

#[test]
fn up_goes_to_the_parent_or_says_why_not() {
    use HeadingMotion::Up;
    assert_eq!(go(DOC, at("### C") + 4, Up, 1), (at("## B"), None));
    assert_eq!(go(DOC, at("### C"), Up, 2), (at("# A"), None));
    assert_eq!(
        go(DOC, at("text"), Up, 1),
        (at("# A"), Some(HeadingError::TopLevel))
    );
    assert_eq!(go(DOC, 3, Up, 1), (0, Some(HeadingError::BeforeFirst)));
}

#[test]
fn only_one_to_six_hashes_then_a_blank_at_a_line_s_start_are_a_heading() {
    let text = "#no\n ## indented\n####### seven\n> # quoted\n#\ttab\n###### six\n";
    let found: Vec<usize> = (0..)
        .scan(0, |from, _| {
            let (to, _) = go(text, *from, HeadingMotion::NextVisible, 1);
            (to < text.len()).then(|| {
                *from = to;
                to
            })
        })
        .collect();
    assert_eq!(
        found,
        [
            text.find("#\ttab").unwrap(),
            text.find("###### six").unwrap()
        ]
    );
}

#[test]
fn a_fence_closes_only_at_as_many_marks_of_its_kind() {
    let text = "````\n```\n# in\n~~~\n# in\n````\n# out\n~~~ x\n```\n# in\n~~~\n# out\n";
    let (to, _) = go(text, 0, HeadingMotion::NextVisible, 1);
    assert_eq!(to, text.find("# out").unwrap());
    let (to, _) = go(text, to, HeadingMotion::NextVisible, 1);
    assert_eq!(to, text.rfind("# out").unwrap());
}

#[test]
fn a_fence_that_never_closes_hides_the_rest() {
    let text = "# A\n```\n# B\n";
    assert_eq!(
        go(text, 0, HeadingMotion::NextVisible, 1),
        (text.len(), None)
    );
}

#[test]
fn crlf_lines_read_as_lf_lines() {
    let text = "# A\r\n```\r\n# in\r\n```\r\n## B\r\n";
    assert_eq!(
        go(text, 0, HeadingMotion::NextVisible, 1),
        (text.find("## B").unwrap(), None)
    );
}

/// A count step that reads past the budget leaves the cursor where the step before it left
/// it, and the budget says it ran out.
#[test]
fn a_step_past_the_budget_stops_where_the_one_before_it_left_the_cursor() {
    let filler = "text\n".repeat((crate::motion::MAX_COMMAND_WALK / 5) + 1);
    let text = format!("# A\n# B\n{filler}# C\n");
    let display = display(&text);
    let mut selection = Selection::at(0);
    let mut budget = WalkBudget::new();
    let moved = move_by_markdown_headings(
        &display,
        &mut selection,
        HeadingMotion::NextVisible,
        2,
        &mut budget,
    );
    assert_eq!(moved, Ok(()));
    assert_eq!(selection.cursor, 4, "the first step, to `# B`");
    assert!(budget.is_spent());
    // Past the budget before the cursor's line, it stays.
    let from = text.len() - 1;
    let mut selection = Selection::at(from);
    let mut budget = WalkBudget::new();
    let _ = move_by_markdown_headings(
        &display,
        &mut selection,
        HeadingMotion::NextVisible,
        -1,
        &mut budget,
    );
    assert_eq!(selection.cursor, from);
    assert!(budget.is_spent());
}

/// Lines of an outline with no fence, each a heading or text.
fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        (1usize..=6, "[a-z ]{0,3}")
            .prop_map(|(level, text)| format!("{} {text}", "#".repeat(level))),
        "[a-z ]{0,4}",
    ]
}

proptest! {
    /// With no fence, each motion goes where Org's goes over the same outline in stars, with
    /// nothing folded.
    #[test]
    fn motions_go_where_org_s_go_over_the_same_outline(
        lines in prop::collection::vec(line(), 0..12),
        newline_at_end in any::<bool>(),
        from in 0usize..80,
        n in -3isize..=3,
    ) {
        let mut text = lines.join("\n");
        if newline_at_end {
            text.push('\n');
        }
        let from = from.min(text.len());
        let stars = text.replace('#', "*");
        let (markdown, org) = (display(&text), display(&stars));
        for motion in [HeadingMotion::NextVisible, HeadingMotion::SameLevel, HeadingMotion::Up] {
            let mut ours = Selection::at(from);
            let mut theirs = Selection::at(from);
            let ours_said =
                move_by_markdown_headings(&markdown, &mut ours, motion, n, &mut WalkBudget::new());
            let theirs_said = move_by_headings(&org, &mut theirs, motion, n, &mut WalkBudget::new());
            prop_assert_eq!(ours.cursor, theirs.cursor, "{:?} {} from {} in {:?}", motion, n, from, text);
            prop_assert_eq!(ours_said, theirs_said);
        }
    }
}
