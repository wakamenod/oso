//! A thought's row: its first line, folded, in the tool rows' columns, and what of a thought's
//! text that line shows.
//!
//! Must not depend on: the app; rows drawn as text and faces.

use super::{first_line, thought_row};
use crate::sessions::native::render::{Face, Rendered};

/// The row of a thought that holds `text`, took `millis`, and is `folded`, in a window `width`
/// wide: its text, and the words in a thought's face.
fn row(text: &str, millis: Option<u64>, folded: bool, width: usize) -> (String, Vec<String>) {
    let mut out = Rendered::default();
    thought_row(&mut out, (text, millis, false), folded, "", width);
    let words = (out.faces.iter())
        .filter(|(_, face)| *face == Face::Thought)
        .map(|(range, _)| out.text[range.clone()].to_owned())
        .collect();
    (out.text, words)
}

#[test]
fn a_folded_thought_shows_its_first_line_in_the_tool_rows_columns() {
    let text = "Finding where the rain chance is read\n\nThen the parser.";
    let (shown, words) = row(text, Some(4200), true, 100);
    assert_eq!(
        shown,
        "▸   Thinking  4.2 s     Finding where the rain chance is read\n"
    );
    assert_eq!(words, ["Finding where the rain chance is read"]);
    // Narrow, the same two cells apart.
    let (shown, _) = row(text, Some(4200), true, 40);
    assert_eq!(shown, "▸   Thinking  4.2 s  Finding where the …\n");
    // Open, its text is under it and not beside it.
    let (shown, _) = row(text, Some(4200), false, 100);
    assert!(
        shown.starts_with("▾   Thinking  4.2 s\n    Finding"),
        "{shown}"
    );
}

#[test]
fn a_thought_with_no_text_shows_its_name_and_time() {
    assert_eq!(row("", Some(773), true, 100).0, "·   Thinking  773 ms\n");
    assert_eq!(row("", None, true, 100).0, "·   Thinking\n");
}

#[test]
fn the_first_line_has_words_and_none_of_the_marks_it_starts_with() {
    let first = |text| first_line(text, false);
    assert_eq!(
        first("\n  \n**Planning the change**\nmore"),
        Some("Planning the change")
    );
    assert_eq!(first("## A heading"), Some("A heading"));
    assert_eq!(first("- an item"), Some("an item"));
    assert_eq!(first("> a quote"), Some("a quote"));
    // Marks inside stay as written, as does what only looks like a mark.
    assert_eq!(first("**a** and **b**"), Some("**a** and **b**"));
    assert_eq!(first("#hashtag"), Some("#hashtag"));
    assert_eq!(first("`a_b` is *read*"), Some("`a_b` is *read*"));
    assert_eq!(first("****"), Some("****"));
    assert_eq!(first(" \n\n"), None);
}

#[test]
fn while_it_streams_its_first_line_shows_once_it_has_ended() {
    assert_eq!(first_line("Finding wh", true), None);
    assert_eq!(first_line("\nFinding where\n", true), Some("Finding where"));
    // A line longer than what is read is cut there, ended or not.
    let long = "a".repeat(2000);
    assert_eq!(first_line(&long, true).map(str::len), Some(1024));
    // Only the first 1024 bytes are read, cut at a character.
    let wide = "漢".repeat(400);
    assert_eq!(first_line(&wide, true).map(str::len), Some(1023));
}

#[test]
fn a_thoughts_words_cannot_reorder_or_break_its_row() {
    let (shown, words) = row("a\u{202e}b\u{7}c\nnext", Some(1000), true, 100);
    assert_eq!(shown.lines().count(), 1, "{shown}");
    assert!(
        !shown.contains('\u{202e}') && !shown.contains('\u{7}'),
        "{shown:?}"
    );
    assert_eq!(words.len(), 1);
}
