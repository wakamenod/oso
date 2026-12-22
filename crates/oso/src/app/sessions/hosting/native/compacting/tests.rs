//! A compaction's line at a transcript's end, as its events and seconds put it.
//!
//! Must not depend on: the app or a window's frame; the tests draw as it does.

use std::time::{Duration, Instant};

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;

use super::super::markdown::tests::native;
use super::super::{Native, draw};
use super::{after_events, compacting_event, put_line};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::native::rows::Changes;

const COMPACTING: &str = r#"{"type":"system","subtype":"status","status":"compacting"}"#;
const SUCCESS: &str =
    r#"{"type":"system","subtype":"status","status":null,"compact_result":"success"}"#;
const FAILURE: &str =
    r#"{"type":"system","subtype":"status","status":null,"compact_result":"failed"}"#;
const NOTE: &str = r#"{"type":"user","isReplay":true,"message":{"content":"Done"}}"#;
const LATER: &str = r#"{"type":"user","isReplay":true,"message":{"content":"Later"}}"#;

fn session() -> (Editor, BufferId, Native) {
    let mut editor = Editor::default();
    let id = editor.add_native_session_buffer("*claude: s*");
    editor.show(id);
    (editor, id, native(id))
}

/// Folds `lines` in as a batch does: the rows, then the compaction's line at `now`. Whether a
/// compaction started or ended.
fn feed(editor: &mut Editor, native: &mut Native, lines: &[&str], now: Instant) -> bool {
    let (mut changes, mut moved) = (Changes::default(), false);
    for line in lines {
        let event = parse(line.as_bytes());
        moved |= compacting_event(native, &event);
        for change in native.rows.apply(event) {
            changes.add(change);
        }
    }
    draw(editor, native, changes);
    after_events(editor, native, now);
    moved
}

fn text(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn the_line_stands_at_the_end_while_it_lasts_and_counts_the_seconds() {
    let (mut editor, id, mut native) = session();
    assert!(!feed(&mut editor, &mut native, &[NOTE], Instant::now()));
    assert!(feed(
        &mut editor,
        &mut native,
        &[COMPACTING],
        Instant::now()
    ));
    let start = Instant::now();
    let line = |seconds| format!("\n… Compacting the conversation · {seconds}s\n");
    assert_eq!(text(&editor, id), format!("  Done\n{}", line(0)));
    // Said again as the summary streams: nothing moves.
    assert!(!feed(&mut editor, &mut native, &[COMPACTING], start));
    // Each second, while a window shows it.
    assert!(put_line(
        &mut editor,
        &mut native,
        start + Duration::from_secs(3)
    ));
    assert!(!put_line(
        &mut editor,
        &mut native,
        start + Duration::from_secs(3)
    ));
    assert_eq!(text(&editor, id), format!("  Done\n{}", line(3)));
    // A row that comes meanwhile stands above it.
    let later = start + Duration::from_secs(4);
    feed(&mut editor, &mut native, &[LATER], later);
    assert_eq!(text(&editor, id), format!("  Done\n\n  Later\n{}", line(4)));
    assert!(feed(&mut editor, &mut native, &[SUCCESS], later));
    assert_eq!(text(&editor, id), "  Done\n\n  Later\n");
    assert!(!native.status.compacting.state.under_way());
}

#[test]
fn a_failed_one_leaves_a_note_and_a_process_end_ends_one() {
    let (mut editor, id, mut native) = session();
    feed(&mut editor, &mut native, &[COMPACTING], Instant::now());
    assert!(feed(&mut editor, &mut native, &[FAILURE], Instant::now()));
    assert_eq!(text(&editor, id), "  Compacting the conversation failed.\n");
    feed(&mut editor, &mut native, &[COMPACTING], Instant::now());
    assert!(native.status.compacting.state.ended());
    put_line(&mut editor, &mut native, Instant::now());
    assert_eq!(text(&editor, id), "  Compacting the conversation failed.\n");
}
