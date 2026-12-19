//! The width's judge on a clock of its own: the 104 and 96 column rules, a change judged once
//! it settled, judging nothing while the width stays, and a choice judged at once.
//!
//! Must not depend on: the editor's windows, the frame or the real clock.

use std::time::{Duration, Instant};

use oso_core::editor::{ReviewChoice, ReviewId, ReviewLayout};
use oso_core::frame::Way;
use oso_core::window::WindowId;

use super::{Judge, SETTLE, SIDE_BY_SIDE, UNIFIED_BELOW};

const AUTO: ReviewChoice = ReviewChoice::Auto;
const UNIFIED: ReviewLayout = ReviewLayout::Unified;
const ACROSS: ReviewLayout = ReviewLayout::Panes(Way::Across);
const DOWN: ReviewLayout = ReviewLayout::Panes(Way::Down);

fn window() -> WindowId {
    oso_core::editor::Editor::default().window().id()
}

/// Two reviews' ids.
fn reviews() -> (ReviewId, ReviewId) {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let (a, _) = editor.add_review(project, "a".into());
    let (b, _) = editor.add_review(project, "b".into());
    (a, b)
}

/// A judge that saw the area at `columns` at `at`, showing the first review.
fn seen(judge: &mut Judge, columns: usize, at: Instant) {
    judge.see([(window(), reviews().0, columns)], at);
}

#[test]
fn automatic_is_side_by_side_from_104_unified_below_96_and_keeps_between() {
    let start = Instant::now();
    for (columns, shown, want) in [
        (104, UNIFIED, ACROSS),
        (103, UNIFIED, UNIFIED),
        (96, ACROSS, ACROSS),
        (100, UNIFIED, UNIFIED),
        (95, ACROSS, UNIFIED),
    ] {
        let mut judge = Judge::default();
        seen(&mut judge, columns, start);
        let judged = judge.want(window(), AUTO, shown, start);
        assert_eq!(judged, Some(want), "{columns} showing {shown:?}");
    }
}

#[test]
fn two_panes_chosen_go_stacked_below_96_and_keep_their_way_between() {
    let start = Instant::now();
    for (columns, shown, want) in [
        (104, UNIFIED, ACROSS),
        (95, ACROSS, DOWN),
        (100, ACROSS, ACROSS),
        (100, DOWN, DOWN),
        (100, UNIFIED, DOWN),
    ] {
        let mut judge = Judge::default();
        seen(&mut judge, columns, start);
        let judged = judge.want(window(), ReviewChoice::Panes, shown, start);
        assert_eq!(judged, Some(want), "{columns} showing {shown:?}");
    }
}

#[test]
fn a_width_is_judged_only_once_it_stayed_the_same_for_the_settle() {
    let start = Instant::now();
    let mut judge = Judge::default();
    seen(&mut judge, 80, start);
    assert_eq!(judge.want(window(), AUTO, UNIFIED, start), Some(UNIFIED));
    assert_eq!(judge.deadline(), None, "nothing settles");
    // A drag past 104 and back and past again: judged once, at the width it rests at.
    let mut at = start;
    for columns in [90, 110, 102, 120] {
        at += Duration::from_millis(30);
        seen(&mut judge, columns, at);
        assert_eq!(judge.want(window(), AUTO, UNIFIED, at), Some(UNIFIED));
    }
    assert_eq!(judge.deadline(), Some(at + SETTLE));
    let rest = at + SETTLE;
    seen(&mut judge, 120, rest);
    assert_eq!(judge.want(window(), AUTO, UNIFIED, rest), Some(ACROSS));
    assert_eq!(judge.deadline(), None);
    // The same width later, as after scrolling: nothing is judged again.
    assert_eq!(
        judge.want(window(), AUTO, ACROSS, rest + SETTLE),
        Some(ACROSS)
    );
}

#[test]
fn a_choice_is_judged_at_once_and_an_area_gone_is_forgotten() {
    let start = Instant::now();
    let mut judge = Judge::default();
    seen(&mut judge, 80, start);
    assert_eq!(judge.want(window(), AUTO, UNIFIED, start), Some(UNIFIED));
    let soon = start + Duration::from_millis(1);
    assert_eq!(
        judge.want(window(), ReviewChoice::Panes, UNIFIED, soon),
        Some(DOWN)
    );
    assert_eq!(
        judge.want(window(), ReviewChoice::Unified, DOWN, soon),
        Some(UNIFIED)
    );
    judge.see([], soon);
    assert_eq!(judge.wanted(window()), None);
    assert_eq!(judge.want(window(), AUTO, UNIFIED, soon), None);
}

#[test]
fn a_window_showing_another_review_is_judged_anew() {
    let start = Instant::now();
    let (a, b) = reviews();
    let mut judge = Judge::default();
    // At 110 the first review went side by side, then the window narrowed to 100 and kept it.
    judge.see([(window(), a, 110)], start);
    assert_eq!(judge.want(window(), AUTO, UNIFIED, start), Some(ACROSS));
    let later = start + SETTLE * 2;
    judge.see([(window(), a, 100)], start + SETTLE);
    assert_eq!(judge.want(window(), AUTO, ACROSS, later), Some(ACROSS));
    // The second review in it, at 100, keeps what it shows: unified.
    judge.see([(window(), b, 100)], later);
    assert_eq!(judge.want(window(), AUTO, UNIFIED, later), Some(UNIFIED));
    assert_eq!(judge.wanted(window()), Some((UNIFIED, 100)));
}

#[test]
fn the_help_of_the_toggle_says_the_widths_judged_by() {
    let registry = crate::commands::registry();
    let toggle = registry.lookup("review-toggle-panes").unwrap();
    let doc = registry.get(toggle).unwrap().doc;
    assert!(doc.contains(&format!("{SIDE_BY_SIDE} columns wide or more")));
    assert!(doc.contains(&format!("stacked below {UNIFIED_BELOW}")));
    assert!(doc.contains(&format!("from {SIDE_BY_SIDE} columns")));
    assert!(doc.contains(&format!("one stream below {UNIFIED_BELOW}")));
}
