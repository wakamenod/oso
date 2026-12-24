//! The faces of a session's rows laid again: once a window shows it, in slices.
//!
//! Must not depend on: the syntax threads or a process.

use oso_core::editor::MatchCells;
use oso_core::kill::Direction;
use oso_core::syntax::Highlight;
use oso_core::window::Screen;

use super::super::MAX_WAITING;
use super::super::faces::SLICE_ROWS;
use super::{REPLY, Setup, reported_on, setup, whole};

#[test]
fn a_session_not_shown_lays_its_faces_and_asks_once_shown() {
    let mut setup = setup();
    setup.feed(&[whole("m", REPLY)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    setup.report(key, reported_on(REPLY, 5..9), true);
    let scratch = (setup.editor.buffers())
        .map(|(id, _)| id)
        .find(|id| *id != setup.buffer);
    let scratch = scratch.expect("scratch");
    setup.editor.show(scratch);
    setup.sync(false);
    setup.natives.replies.opener = Some(Box::new(setup.stand.clone()));
    let opened = setup.opened().len();

    // On while hidden: nothing is laid or asked for, and a reply whole since waits too.
    assert!(!setup.sync(true));
    setup.feed(&[whole("m2", "two")]);
    setup.sync(true);
    assert_eq!(setup.opened().len(), opened, "nothing asked while hidden");
    assert_eq!(setup.at(0), None);

    setup.editor.show(setup.buffer);
    assert!(setup.sync(true), "laid once shown");
    assert_eq!(setup.at(0), Some(Highlight::SessionQuiet));
    let texts: Vec<String> = setup.opened()[opened..]
        .iter()
        .map(|(.., text)| text.clone())
        .collect();
    assert_eq!(texts, ["two", REPLY], "then asked, the newest first");
}

#[test]
fn faces_are_laid_again_for_what_shows_at_once_and_the_rest_in_slices() {
    let mut setup = setup();
    let replies = 2 * SLICE_ROWS + 10;
    let lines: Vec<String> = (0..replies)
        .map(|n| whole(&format!("m{n}"), REPLY))
        .collect();
    setup.feed(&lines);
    setup.sync(true);
    setup.sync(false);
    // At the conversation's start: its first rows show.
    setup.editor.show(setup.buffer);
    (setup.editor.current_mut().0.selections).move_primary(0);
    setup.editor.follow_cursor();
    // Each row but the first has a blank line before it.
    let width = setup.text().len().div_ceil(replies);
    let heading = |setup: &Setup, row: usize| setup.at(row * width + 2);
    let marked = Some(Highlight::SessionHeading);

    assert!(setup.sync(true), "a frame is due");
    assert_eq!(heading(&setup, 0), marked, "what shows");
    assert_eq!(heading(&setup, replies - 1), marked, "the newest");
    assert_eq!(heading(&setup, SLICE_ROWS), None, "waits");
    assert!(setup.natives.replies.waiting.is_empty(), "none asked yet");
    // A row drawn meanwhile has its faces, and is asked for with the others.
    setup.feed(&[whole("last", REPLY)]);
    assert!(setup.sync(true));
    assert_eq!(heading(&setup, SLICE_ROWS), marked);
    assert!(setup.natives.replies.waiting.is_empty());
    assert_eq!(heading(&setup, replies), marked);
    // Off and on again starts over.
    setup.sync(false);
    assert_eq!(heading(&setup, 0), None);
    for _ in 0..3 {
        assert!(setup.natives.replies.waiting.is_empty());
        assert!(setup.sync(true));
    }
    assert_eq!(setup.natives.replies.waiting.len(), MAX_WAITING);
    assert!((0..=replies).all(|row| heading(&setup, row) == marked));
    assert!(!setup.sync(true), "done");
}

#[test]
fn a_row_drawn_for_another_width_takes_its_faces_and_its_report_as_drawn() {
    const TABLE: &str =
        "| a | b |\n|---|---|\n| c | some words that wrap in a narrow window |\n\n`d` e";
    let mut setup = setup();
    setup.feed(&[whole("m", TABLE)]);
    setup.sync(true);
    let key = setup.opened()[0].0;
    let drawn = setup.text();
    // A window's new width, for which the row is not drawn yet.
    let native = setup.natives.map.get_mut(&super::SESSION).expect("session");
    assert!(native.rows.set_width(30).is_empty());
    let word = TABLE.find(" e").unwrap() + 1;
    assert!(setup.report(key, reported_on(TABLE, word..word + 1), true));
    let at = |setup: &Setup, shown: &str| setup.at(drawn.rfind(shown).expect("drawn"));
    assert_eq!(at(&setup, "e\n"), Some(Highlight::Keyword));
    setup.sync(false);
    setup.sync(true);
    assert_eq!(setup.text(), drawn);
    assert_eq!(at(&setup, "└"), Some(Highlight::SessionTable));
    assert_eq!(at(&setup, "d e"), Some(Highlight::SessionCode));
}

/// The mark on the breaks of a fence's lines (ADR 0351, step 4) is for the band alone: a copy and
/// the cells of a search's match are as with no highlight, over an empty line of the code too.
#[test]
fn the_mark_of_a_codes_breaks_changes_no_copy_and_no_match() {
    const CODE: &str = "a\n\n```\nfn a\n\nfn b\n```\n\nc";
    let seen = |on: bool| {
        let mut setup = setup();
        setup.feed(&[whole("m", CODE)]);
        setup.sync(on);
        let text = setup.text();
        let start = text.find("fn a").expect("drawn");
        // The breaks of a line of code, of an empty one, and of the last one.
        let breaks = [start + 4, start + 5, text.find("fn b").expect("drawn") + 4];
        assert!(breaks.iter().all(|at| text.as_bytes()[*at] == b'\n'));
        let marks = breaks.map(|at| setup.at(at));
        (setup.editor)
            .kill(
                std::iter::once(start..breaks[2] + 1),
                Direction::Forward,
                true,
            )
            .expect("copied");
        let copied = setup.editor.kill_ring().get(0).expect("a kill").joined();
        assert_eq!(copied, text[start..=breaks[2]]);
        setup.editor.current_mut().0.selections.move_primary(0);
        assert!(setup.editor.isearch_begin(false, false));
        setup.editor.isearch_add("fn a\n\n");
        let window = setup.editor.tiled().0.id();
        let (mut screen, mut cells) = (Screen::default(), MatchCells::default());
        setup.editor.screen_of(window, &mut screen);
        setup.editor.isearch_cells(window, &screen, &mut cells);
        assert!(!cells.current.is_empty(), "found over the breaks");
        (marks, (text, copied, cells.current, cells.others))
    };
    let ((marks, with), (none, without)) = (seen(true), seen(false));
    assert_eq!(with, without);
    assert_eq!(none, [None; 3]);
    assert_eq!(marks, [Some(Highlight::SessionCode); 3]);
}
