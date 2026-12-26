//! Earlier turns put in above live rows: what is in view and the point stay, wherever they are, and what is drawn is
//! what a session with all of its turns draws.
//!
//! Must not depend on: a process, the syntax threads or the person's transcripts.

use oso_core::editor::Editor;

use super::super::tests::{reply, session, slices, text};
use super::super::{SLICE_BYTES, draw_added};
use super::*;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::event::Event;

fn past(turns: usize, bytes: usize) -> Past {
    let said = (0..turns).flat_map(|n| {
        let Event::Message(message) = parse(reply(1000 + n, bytes).as_bytes()) else {
            panic!("a reply");
        };
        let prompt = Said::Prompt {
            text: format!("ask {n}"),
            uuid: None,
            images: Default::default(),
        };
        [prompt, Said::Assistant(message)]
    });
    Past {
        said: said.collect(),
        by_opencode: true,
        ..Past::default()
    }
}

/// A session taken over with `replies` live replies drawn, and the rows kept free above them.
fn live(replies: usize) -> (Editor, Native, Range<usize>) {
    let (mut editor, mut native) = session(0, 0);
    let first = native.rows.rows().len();
    native
        .rows
        .hide_note("Its earlier turns, as Claude Code's transcript records them.");
    draw_added(&mut editor, &mut native, 0);
    let free = keep_free(&mut native);
    assert_eq!((first, native.placed.end()), (free.start, 0));
    let from = native.rows.rows().len();
    for n in 0..replies {
        let _ = native.rows.apply(parse(reply(n, 600).as_bytes()));
    }
    draw_added(&mut editor, &mut native, from);
    (editor, native, free)
}

/// The text from the view's top on, and from the point on.
fn seen(editor: &Editor, native: &Native) -> (String, String) {
    let window = editor
        .windows()
        .find(|window| window.buffer() == native.buffer)
        .unwrap();
    let all = text(editor, native);
    let point = window.selections.primary().cursor;
    (
        all[window.scroll().start..].to_owned(),
        all[point..].to_owned(),
    )
}

#[test]
fn the_text_in_view_and_the_point_stay_where_they_are() {
    // The start of the buffer, inside a reply, and the start of a later one.
    for (top, point) in [(0, 0), (0, 40), (1, 1), (130, 200), (700, 900)] {
        let (mut editor, mut native, free) = live(12);
        let id = (editor.windows())
            .find(|window| window.buffer() == native.buffer)
            .unwrap()
            .id();
        let at = |offset: usize| {
            let all = text(&editor, &native);
            (offset..).find(|at| all.is_char_boundary(*at)).unwrap()
        };
        // A view starts at a row's start.
        let all = text(&editor, &native);
        let (top, point) = (
            all[..at(top)].rfind('\n').map_or(0, |end| end + 1),
            at(point),
        );
        let mut scroll = editor
            .windows()
            .find(|window| window.id() == id)
            .unwrap()
            .scroll();
        scroll.start = top;
        editor.restore_positions_in(id, oso_core::selection::SelectionSet::new(point), scroll);
        let before = seen(&editor, &native);
        fill(&mut native, free, past(200, 4 << 10));
        assert!(slices(&mut editor, &mut native) > 1);
        let after = seen(&editor, &native);
        assert_eq!(before.1, after.1, "the point, from {top} and {point}");
        assert_eq!(before.0, after.0, "the view, from {top} and {point}");
        assert!(
            text(&editor, &native)
                .trim_start()
                .starts_with("Its earlier turns, as opencode sent them")
        );
    }
}

#[test]
fn a_view_at_the_end_stays_at_the_end() {
    let (mut editor, mut native, free) = live(12);
    let id = (editor.windows())
        .find(|window| window.buffer() == native.buffer)
        .unwrap()
        .id();
    let scroll = editor
        .windows()
        .find(|window| window.id() == id)
        .unwrap()
        .scroll();
    let end = text(&editor, &native).len();
    editor.restore_positions_in(id, oso_core::selection::SelectionSet::new(end), scroll);
    fill(&mut native, free, past(200, 4 << 10));
    let mut slice = SLICE_BYTES;
    while super::super::draw_slice(&mut editor, &mut native, &mut slice) {
        slice = SLICE_BYTES;
        assert_eq!(seen(&editor, &native).1, "");
    }
}

/// None of opencode's: nothing is said of turns that are not there.
#[test]
fn a_conversation_with_no_earlier_turn_draws_nothing() {
    let (editor, mut native, free) = live(1);
    let before = text(&editor, &native);
    fill(&mut native, free, past(0, 0));
    assert!(native.earlier.is_empty());
    assert_eq!(text(&editor, &native), before);
}
