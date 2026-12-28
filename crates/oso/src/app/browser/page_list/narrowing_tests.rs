//! What narrows the list: which rows a word leaves, and what is marked in them.
//!
//! Must not depend on: the app or CEF; rows and words in, rows and text out.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::review::Filter;

use super::super::rows::{Look, Row, Shown, Whose, draw};
use super::super::screen::Screen;
use super::has;

fn row(title: &str, address: &str) -> Row {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", ""));
    Row {
        buffer: editor.add_internal_buffer("b", Mode::PageList),
        title: title.into(),
        address: address.into(),
        whose: Whose::Person,
        shown: Shown::Nowhere,
        icon: None,
        side: None,
        group: None,
        also: Vec::new(),
        refused: Vec::new(),
        quiet: false,
    }
}

fn found(typed: &str, row: &Row) -> bool {
    has(&Filter::new(typed).unwrap(), row)
}

#[test]
fn each_word_is_in_the_title_or_the_address() {
    let tides = row("Tide tables", "https://harbour.example/tables");
    assert!(found("tide harb", &tides), "one in each");
    assert!(found("TABLES", &row("TABLES", "")) && !found("TABLES", &tides));
    assert!(!found("tide moon", &tides));
    assert!(found("tide !moon", &tides) && !found("tide !harbour", &tides));
    assert!(!found("t.de", &tides), "a word is no pattern");
}

#[test]
fn a_site_s_text_is_matched_as_the_row_shows_it() {
    // A control or a change of direction inside a word hides nothing from what is typed.
    let hidden = row("ti\u{202e}des\u{7}", "https://e.example/");
    assert!(found("tides", &hidden));
    assert!(!found("\u{202e}", &hidden));
}

#[test]
fn what_was_found_is_marked_where_the_row_shows_it() {
    let rows = [
        row("Tide tables", "https://tide.example/"),
        row(&format!("{}tide", "x".repeat(80)), "https://e.example/"),
    ];
    let lines = Screen::new(2, 4).lines(0);
    let marked = |typed: &str| {
        let drawn = draw(&rows, 0, (&lines, 60), Filter::new(typed).as_ref());
        (drawn.looks.iter())
            .filter(|(_, look)| *look == Look::Found)
            .map(|(range, _)| (range.start, drawn.text[range.clone()].to_owned()))
            .collect::<Vec<_>>()
    };
    let tide = marked("tide");
    let words: Vec<&str> = tide.iter().map(|(_, word)| word.as_str()).collect();
    assert_eq!(words, ["Tide", "tide"], "not the one the cut hides");
    assert!(marked("!tide").is_empty() && marked("").is_empty());
}

#[test]
fn a_list_that_a_word_leaves_empty_says_so() {
    let filter = Filter::new("moon");
    let drawn = draw(&[], 0, (&[], 60), filter.as_ref());
    assert_eq!((drawn.text.as_str(), drawn.cursor), ("No page matches", 0));
    assert_eq!(draw(&[], 0, (&[], 60), None).text, "");
}
