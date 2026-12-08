//! `*Bookmarks*` as text, and which page `RET` goes to: a row a bookmark with its host's
//! letter, its title and its address, cut to its column, only the rows that fit, the keys; a
//! page of the side's that shows the address already.
//!
//! Must not depend on: the app or CEF; rows and pages in, text and a buffer out.

use oso_core::editor::Editor;

use super::super::super::pages::Page;
use super::{Bookmark, Look, chosen_index, draw, scrolled, showing};

fn row(title: &str, address: &str) -> Bookmark {
    Bookmark {
        address: address.into(),
        title: title.into(),
    }
}

#[test]
fn a_row_shows_its_host_s_letter_its_title_and_its_address_then_the_keys() {
    let rows = [
        row("Docs", "https://docs.rs/regex"),
        row("Local", "http://127.0.0.1:8765/a"),
    ];
    let drawn = draw(&rows, 1, 0, (60, 4), &[]);
    let lines: Vec<&str> = drawn.text.split('\n').collect();
    assert_eq!(lines[0], "D  Docs   https://docs.rs/regex");
    assert_eq!(lines[1], "1  Local  http://127.0.0.1:8765/a");
    assert_eq!(lines[2], "");
    assert_eq!(lines[3], "RET Open  k Delete  g Refresh  q Quit");
    let second = drawn.text.find("1  Local").unwrap();
    assert_eq!(drawn.cursor, second);
    assert!(drawn.looks.contains(&(second..second + 1, Look::Strong)));
}

#[test]
fn a_title_loses_its_controls_and_bidi_and_is_cut_to_its_column() {
    let rows = [row(
        "Evil\u{202e}title\nwith a very long tail that goes on",
        "https://example.com/a/very/long/path/indeed",
    )];
    let drawn = draw(&rows, 0, 0, (40, 1), &[]);
    let first = drawn.text.split('\n').next().unwrap();
    assert!(!first.contains('\u{202e}') && !first.contains('\n'));
    assert!(first.contains('…'), "{first}");
    let width: usize = super::cells(first);
    assert!(width <= 40, "{first}");
}

#[test]
fn only_the_rows_that_fit_are_written_and_the_chosen_one_stays_in_view() {
    let rows: Vec<Bookmark> = (0..30)
        .map(|n| row(&format!("T{n}"), &format!("https://e.example/{n}")))
        .collect();
    let drawn = draw(&rows, 12, 10, (60, 3), &[]);
    let lines: Vec<&str> = drawn.text.split('\n').collect();
    assert_eq!(lines.len(), 5, "three rows, a blank and the keys");
    assert!(lines[0].contains("T10") && lines[2].contains("T12"));
    assert_eq!(scrolled(10, 12, 3), 10);
    assert_eq!(scrolled(10, 13, 3), 11);
    assert_eq!(scrolled(10, 4, 3), 4);
    assert_eq!(chosen_index(&rows, Some("https://e.example/7")), Some(7));
    assert_eq!(chosen_index(&rows, Some("https://gone/")), Some(0));
    assert_eq!(chosen_index(&[], None), None);
}

#[test]
fn ret_goes_to_a_person_s_page_of_the_side_that_shows_the_address() {
    let mut editor = Editor::default();
    let mut page = |address: &str| {
        let buffer = editor.add_page_buffer("*web*");
        Page::new(buffer, address.into(), String::new())
    };
    let mut agent = page("https://a.example/x");
    agent.agent = Some(crate::channel::Connection { run: 1, number: 1 });
    let mut gone = page("https://a.example/x");
    gone.gone = true;
    let other_side = page("https://a.example/x");
    let mine = page("https://a.example/x#part");
    let elsewhere = page("https://b.example/");
    let pages = [agent, gone, other_side, mine, elsewhere];
    let others = pages[2].buffer;
    let listed = |page: &Page| page.buffer != others;
    assert_eq!(
        showing(&pages, "https://a.example/x", listed),
        Some(pages[3].buffer)
    );
    assert_eq!(showing(&pages, "https://c.example/", listed), None);
}

#[test]
fn a_row_with_a_picture_leaves_its_letter_s_cells_blank_for_it() {
    let rows = [
        row("Docs", "https://docs.rs/regex"),
        row("Local", "http://127.0.0.1:8765/a"),
    ];
    let picture = super::Icon(oso_render::PaneImage {
        id: 1,
        version: 1,
        keep: false,
        width: 1,
        height: 1,
        pixels: vec![0, 0, 0, 255].into(),
    });
    let drawn = draw(&rows, 0, 0, (60, 4), &[Some(picture), None]);
    let lines: Vec<&str> = drawn.text.split('\n').collect();
    assert_eq!(lines[0], "   Docs   https://docs.rs/regex");
    assert_eq!(lines[1], "1  Local  http://127.0.0.1:8765/a");
}
