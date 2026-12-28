//! `*Bookmarks*` as text, and which page `RET` goes to: a row a bookmark with its host's
//! letter, its title and its address, cut to its column, only the rows that fit; a
//! page of the side's that shows the address already.
//!
//! Must not depend on: the app or CEF; rows and pages in, text and a buffer out.

use oso_core::editor::Editor;
use oso_core::frame::FrameSize;

use super::super::super::page_list::screen::Screen;
use super::super::super::pages::Page;
use super::{Bookmark, Look, chosen_index, delete_question, draw, showing};

fn row(title: &str, address: &str) -> Bookmark {
    Bookmark {
        address: address.into(),
        title: title.into(),
    }
}

#[test]
fn a_row_shows_its_host_s_letter_its_title_and_its_address() {
    let rows = [
        row("Docs", "https://docs.rs/regex"),
        row("Local", "http://127.0.0.1:8765/a"),
    ];
    let drawn = draw(&rows, 1, (&Screen::new(2, 4).lines(0), 60), &[]);
    let lines: Vec<&str> = drawn.text.split('\n').collect();
    assert_eq!(lines[0], "D  Docs   https://docs.rs/regex");
    assert_eq!(lines[1], "1  Local  http://127.0.0.1:8765/a");
    assert_eq!(lines.len(), 2, "no line of keys: the float's edge has them");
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
    let drawn = draw(&rows, 0, (&Screen::new(1, 1).lines(0), 40), &[]);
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
    let drawn = draw(&rows, 12, (&Screen::new(30, 5).lines(10), 60), &[]);
    let lines: Vec<&str> = drawn.text.split('\n').collect();
    assert_eq!(lines.len(), 5);
    assert_eq!((lines[0], lines[4]), ("↑ 10 more rows", "↓ 17 more rows"));
    assert!(lines[1].contains("T10") && lines[3].contains("T12"));
    assert!(
        drawn.text[drawn.cursor..].contains("T12") && !drawn.text[drawn.cursor..].contains("T11")
    );
    assert!(drawn.looks.contains(&(0..lines[0].len(), Look::Quiet)));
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
    let drawn = draw(
        &rows,
        0,
        (&Screen::new(2, 4).lines(0), 60),
        &[Some(picture), None],
    );
    let lines: Vec<&str> = drawn.text.split('\n').collect();
    assert_eq!(lines[0], "   Docs   https://docs.rs/regex");
    assert_eq!(lines[1], "1  Local  http://127.0.0.1:8765/a");
}

#[test]
fn the_question_before_a_delete_names_a_site_whole_or_not_at_all() {
    const SITE: &str = "a-long-name-of-a-host.bank.example.evil.example";
    let untitled = row("", &format!("https://{SITE}/{}", "path/".repeat(60)));
    let asked = |columns| {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 24, columns });
        delete_question(&editor, &untitled)
    };
    let mut by_site = 0;
    for columns in 8..140 {
        let question = asked(columns);
        by_site += usize::from(question == format!("Delete bookmark https://{SITE}…?"));
        assert!(
            question.contains(SITE) || !question.contains("bank"),
            "{columns}: {question}"
        );
    }
    assert!(
        by_site > 0,
        "a width with room for the site and not the path"
    );
    assert_eq!(asked(8), "Delete bookmark https://…?");
    let titled = row("Docs", "https://docs.rs/");
    let editor = Editor::default();
    assert_eq!(delete_question(&editor, &titled), "Delete bookmark Docs?");
}
