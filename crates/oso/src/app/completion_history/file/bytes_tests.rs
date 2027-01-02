//! The file's very bytes (ADR 0295): what an oso that is there reads and writes must not change
//! with the code that it shares with other files.
//!
//! Must not depend on: the popup or the window.

use super::*;

/// What [`history`] is in the file.
const BYTES: &str = concat!(
    r#"{"cleared":5,"version":1}"#,
    "\n",
    r#"{"at":13,"label":"\"a\\b\" 日本","mode":"Rust"}"#,
    "\n",
    r#"{"at":12,"label":"new","mode":"Ruby"}"#,
    "\n",
    r#"{"at":11,"label":"each","mode":"Ruby"}"#,
    "\n",
    r#"{"at":10,"label":"new","mode":"Ruby"}"#,
    "\n",
);

/// A clear, then a choice made twice, one between, and one with letters JSON escapes.
fn history() -> History {
    let mut history = History::default();
    history.clear(5);
    history.note("Ruby", "new", 10);
    history.note("Ruby", "each", 11);
    history.note("Ruby", "new", 12);
    history.note("Rust", "\"a\\b\" 日本", 13);
    history
}

#[test]
fn the_files_bytes_are_as_they_always_were_and_read_back() {
    let history = history();
    assert_eq!(text(&history), BYTES);
    let read_back: History = parse(BYTES.as_bytes()).unwrap();
    assert_eq!(read_back.entries, history.entries);
    assert_eq!(read_back.cleared(), 5);
    assert_eq!(text(&read_back), BYTES);
}
