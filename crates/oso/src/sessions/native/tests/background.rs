//! What a native session's stream says of its background work (ADR 0165, part 4b, amended
//! 2026-11-29): the list's count as it changes, and nothing of it a row.
//!
//! Must not depend on: the editor or the UI; lines of the stream.

use std::path::PathBuf;

use super::super::rows::Rows;
use super::{events, read};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::event::Event;

/// A background shell and a `Monitor`, recorded without `--safe-mode` or the partial
/// messages: the turn ends while both run, and each that ends starts a turn of its own.
const BACKGROUND_2_1_332: &str = include_str!("../fixtures/2.1.332/background.jsonl");

#[test]
fn background_work_is_said_by_its_list_as_it_changes() {
    let counts: Vec<usize> = events(BACKGROUND_2_1_332)
        .into_iter()
        .filter_map(|event| match event {
            Event::Background { tasks } => Some(tasks),
            Event::Unreadable { .. } => panic!("every line reads"),
            _ => None,
        })
        .collect();
    assert_eq!(counts, [1, 2, 1, 0]);
    // Nothing of it is a row.
    let mut rows = Rows::new(PathBuf::from("/work/probe"));
    let line =
        r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b"}]}"#;
    assert!(read(&mut rows, line).is_empty());
    // A list of another shape says nothing.
    for line in [
        r#"{"type":"system","subtype":"background_tasks_changed"}"#,
        r#"{"type":"system","subtype":"background_tasks_changed","tasks":{}}"#,
    ] {
        assert!(matches!(parse(line.as_bytes()), Event::Other(_)), "{line}");
    }
}
