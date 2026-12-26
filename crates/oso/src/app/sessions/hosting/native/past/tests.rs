//! A session's earlier turns drawn in slices (ADR 0207): the newest and the note before them
//! at once, the rest the newest first, each slice within its bound, ending as drawn whole.
//!
//! Must not depend on: the syntax threads, a process or the person's transcripts.

use oso_core::buffer::Buffer;
use oso_core::frame::FrameSize;
use serde_json::json;

use super::super::markdown::tests::native;
use super::*;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::rows::RowChange;

/// A session shown in a window that wraps, its rows `replies` whole replies of `bytes` each
/// and a note before them, none drawn yet.
pub(super) fn session(replies: usize, bytes: usize) -> (Editor, Native) {
    let mut editor = Editor::with_buffer(Buffer::from_text("*scratch*", ""));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    let buffer = editor.add_native_session_buffer("*claude: a*");
    editor.set_wraps(buffer, true);
    editor.show(buffer);
    let mut native = native(buffer);
    let _ = native.rows.set_width(78);
    let _ = native
        .rows
        .note("Its earlier turns, as Claude Code's transcript records them.");
    for n in 0..replies {
        let _ = native.rows.apply(parse(reply(n, bytes).as_bytes()));
    }
    (editor, native)
}

/// Whole reply `n`, of about `bytes`, that names a path and an address.
pub(super) fn reply(n: usize, bytes: usize) -> String {
    let line = format!("Reply {n} names src/main.rs and https://example.com/{n}.\n\n");
    let text = line.repeat(bytes / line.len() + 1);
    json!({"type": "assistant", "message": {"id": format!("m{n}"), "content": [{"type": "text", "text": text}]}})
        .to_string()
}

pub(super) fn text(editor: &Editor, native: &Native) -> String {
    editor.buffer(native.buffer).unwrap().text().to_string()
}

/// What the session's rows draw all at once.
fn whole(replies: usize, bytes: usize) -> String {
    let (mut editor, mut native) = session(replies, bytes);
    draw_added(&mut editor, &mut native, 0);
    text(&editor, &native)
}

/// Draws slices until none waits; how many there were.
pub(super) fn slices(editor: &mut Editor, native: &mut Native) -> usize {
    let mut count = 0;
    while !native.earlier.is_empty() {
        let before = text(editor, native).len();
        let mut slice = SLICE_BYTES;
        assert!(draw_slice(editor, native, &mut slice));
        // Within the bound, but for the row that passed it.
        assert!(text(editor, native).len() - before < SLICE_BYTES + (16 << 10));
        count += 1;
        assert!(count < 1000);
    }
    count
}

#[test]
fn the_note_and_the_newest_come_at_once_and_the_rest_in_slices_the_newest_first() {
    let all = whole(200, 4 << 10);
    let (mut editor, mut native) = session(200, 4 << 10);
    draw_newest(&mut editor, &mut native, 0, 1, Some(SLICE_BYTES));
    let first = text(&editor, &native);
    // The note, then the newest, with nothing between them yet.
    let note = native.placed.start(1);
    assert!(
        first[..note].starts_with("  Its earlier turns"),
        "{first:.80}"
    );
    assert!(first.len() < all.len() / 2);
    assert!(all.ends_with(&first[note..]));
    assert!(native.earlier.waits(1) && !native.earlier.waits(200));
    assert_eq!(
        native.placed.start(1),
        native.placed.start(2),
        "takes no bytes"
    );
    let mut newest = text(&editor, &native).len();
    // Each slice goes before what is drawn: the newest that wait first.
    let mut slice = SLICE_BYTES;
    assert!(draw_slice(&mut editor, &mut native, &mut slice));
    let after = text(&editor, &native);
    assert!(after.len() > newest);
    assert!(after.ends_with(&first[note..]));
    newest = after.len();
    assert!(slices(&mut editor, &mut native) > 1);
    assert!(text(&editor, &native).len() > newest);
    assert_eq!(text(&editor, &native), all);
}

#[test]
fn a_row_that_waits_and_changes_is_drawn_at_once_and_its_slice_draws_it_as_it_was() {
    let all = whole(100, 4 << 10);
    let (mut editor, mut native) = session(100, 4 << 10);
    draw_newest(&mut editor, &mut native, 0, 1, Some(SLICE_BYTES));
    assert!(native.earlier.waits(5));
    draw(&mut editor, &mut native, [RowChange::Changed(5)]);
    let start = native.placed.start(5);
    assert!(native.placed.start(6) > start);
    let row = &text(&editor, &native)[start..native.placed.start(6)];
    assert!(row.trim_start().starts_with("Reply 4 "), "{row:.40}");
    slices(&mut editor, &mut native);
    assert_eq!(text(&editor, &native), all);
}

#[test]
fn rows_added_while_earlier_ones_wait_go_after_them() {
    let (mut editor, mut native) = session(100, 4 << 10);
    let _ = native.rows.apply(parse(reply(100, 64).as_bytes()));
    draw_added(&mut editor, &mut native, 0);
    let all = text(&editor, &native);
    let (mut editor, mut native) = session(100, 4 << 10);
    draw_newest(&mut editor, &mut native, 0, 1, Some(SLICE_BYTES));
    let changes = native.rows.apply(parse(reply(100, 64).as_bytes()));
    draw(&mut editor, &mut native, changes);
    slices(&mut editor, &mut native);
    assert_eq!(text(&editor, &native), all);
}

#[test]
fn a_reply_past_a_slice_is_drawn_whole_in_one() {
    let all = whole(3, SLICE_BYTES * 2);
    let (mut editor, mut native) = session(3, SLICE_BYTES * 2);
    draw_newest(&mut editor, &mut native, 0, 1, Some(SLICE_BYTES));
    assert!(native.earlier.waits(2) && !native.earlier.waits(3));
    let mut count = 0;
    while !native.earlier.is_empty() {
        let mut slice = SLICE_BYTES;
        assert!(draw_slice(&mut editor, &mut native, &mut slice));
        count += 1;
    }
    assert_eq!(count, 2, "one row each");
    assert_eq!(text(&editor, &native), all);
}
