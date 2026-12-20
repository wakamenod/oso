//! The list of the open pages as text: a row a page with its icon's letter, its title, its
//! address and its marks, a site's text cleaned and cut to its column, and only the rows that
//! fit.
//!
//! Must not depend on: the app or CEF; rows in, text out.

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::Editor;

use oso_render::PaneImage;

use super::{Icon, Look, Row, Shown, Size, Whose, draw, lines_of, rows_shown, scrolled};

/// A buffer's id, the `n`th of a new editor's.
fn id(n: u64) -> BufferId {
    let mut editor = Editor::with_buffer(Buffer::from_text("a", ""));
    let mut id = editor.add_internal_buffer("b", Mode::PageList);
    for _ in 0..n {
        id = editor.add_internal_buffer("b", Mode::PageList);
    }
    id
}

fn row(n: u64, title: &str, address: &str) -> Row {
    Row {
        buffer: id(n),
        title: title.into(),
        address: address.into(),
        whose: Whose::Person,
        shown: Shown::Nowhere,
        icon: None,
        group: None,
        also: Vec::new(),
        refused: Vec::new(),
        quiet: false,
    }
}

/// A row of the list of every page, in `group`, also of `also`.
fn grouped(n: u64, title: &str, group: &str, also: &[&str]) -> Row {
    Row {
        group: Some(group.into()),
        also: also.iter().map(|name| (*name).to_owned()).collect(),
        ..row(n, title, "http://127.0.0.1/")
    }
}

const SIZE: Size = Size {
    columns: 60,
    rows: 6,
};

/// The lines of `text`.
fn lines(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

#[test]
fn a_row_shows_an_icon_s_letter_the_title_and_the_address() {
    let rows = [
        row(1, "Docs", "https://docs.rs/regex"),
        row(2, "Example", "http://127.0.0.1:8765/a"),
    ];
    let drawn = draw(&rows, 1, 0, SIZE);
    let lines = lines(&drawn.text);
    assert_eq!(lines[0], "D  Docs     https://docs.rs/regex");
    assert_eq!(lines[1], "1  Example  http://127.0.0.1:8765/a");
    assert_eq!(lines.len(), 2, "no line of keys: the float's edge has them");
    let second = drawn.text.find("1  Example").unwrap();
    assert_eq!(drawn.cursor, second);
    assert!(drawn.looks.contains(&(second..second + 1, Look::Icon)));
}

#[test]
fn a_page_with_no_browser_has_a_quiet_title() {
    let mut rows = [
        row(1, "Saved", "https://a.example/"),
        row(2, "Open", "https://b.example/"),
    ];
    rows[0].quiet = true;
    let drawn = draw(&rows, 0, 0, SIZE);
    let title_look = |title: &str| {
        let at = drawn.text.find(title).unwrap();
        (drawn.looks.iter())
            .find(|(range, _)| range.start == at)
            .map(|(_, look)| *look)
    };
    assert_eq!(title_look("Saved"), Some(Look::Quiet));
    assert_eq!(title_look("Open"), None);
}

#[test]
fn marks_say_whose_a_page_is_and_where_it_shows() {
    let mut rows = [
        row(1, "Mine", "https://a.example/"),
        row(2, "Lent", "https://b.example/"),
        row(3, "Theirs", "https://c.example/"),
        row(4, "Read", "https://d.example/"),
    ];
    rows[0].shown = Shown::Here;
    rows[1].whose = Whose::Lent;
    rows[1].shown = Shown::Elsewhere;
    rows[2].whose = Whose::Agent;
    // A page of the person's that agents may read unlent (ADR 0293).
    rows[3].whose = Whose::Read;
    let drawn = draw(&rows, 2, 0, SIZE);
    let lines = lines(&drawn.text);
    assert!(lines[0].ends_with("here"), "{:?}", lines[0]);
    assert!(lines[1].ends_with("lent shown"), "{:?}", lines[1]);
    assert!(lines[2].trim_end().ends_with("agent"), "{:?}", lines[2]);
    assert!(lines[3].trim_end().ends_with("read"), "{:?}", lines[3]);
}

#[test]
fn a_page_says_what_it_was_refused_after_its_marks_cut_to_24_cells() {
    let mut rows = [
        row(1, "Asks", "https://a.example/"),
        row(2, "Quiet", "https://b.example/"),
    ];
    rows[0].shown = Shown::Here;
    rows[0].refused = vec!["notifications".into(), "location".into()];
    rows[1].refused = vec!["location".into()];
    let drawn = draw(&rows, 0, 0, SIZE);
    let lines = lines(&drawn.text);
    // A long note is cut to its 24 cells, a short one whole.
    assert!(
        lines[0].ends_with("here refused: notifications,…"),
        "{:?}",
        lines[0]
    );
    assert!(lines[1].ends_with(" refused: location"), "{:?}", lines[1]);
}

#[test]
fn a_site_s_text_loses_its_controls_and_bidi_and_is_cut_to_its_column() {
    let long = "A".repeat(200);
    let rows = [row(
        1,
        &format!("x\u{202e}y\u{7}z{long}"),
        &format!("https://e.example/{long}"),
    )];
    let drawn = draw(&rows, 0, 0, SIZE);
    let first = lines(&drawn.text)[0];
    assert!(!first.contains('\u{202e}') && !first.contains('\u{7}'));
    assert!(first.starts_with("E  xy zA"), "{first:?}");
    assert_eq!(first.matches('…').count(), 2, "{first:?}");
    assert_eq!(first.chars().count(), 60, "{first:?}");
}

#[test]
fn only_the_rows_that_fit_are_written_from_the_top_shown() {
    let rows: Vec<Row> = (0..10)
        .map(|at| row(at, &format!("Page {at}"), "https://a.example/"))
        .collect();
    let drawn = draw(&rows, 7, 5, SIZE);
    let lines = lines(&drawn.text);
    assert_eq!(lines.len(), 5, "pages 5 to 9, the last");
    assert!(lines[0].starts_with("A  Page 5"));
    assert!(lines[4].starts_with("A  Page 9"));
    // A float of six rows shows six.
    assert_eq!(draw(&rows, 2, 0, SIZE).text.lines().count(), 6);
}

#[test]
fn the_top_row_moves_only_to_keep_the_chosen_one_in_view() {
    assert_eq!(scrolled(0, 3, 4), 0);
    assert_eq!(scrolled(0, 4, 4), 1);
    assert_eq!(scrolled(5, 2, 4), 2);
    assert_eq!(scrolled(2, 5, 4), 2);
}

#[test]
fn an_address_with_no_plain_host_has_a_dot_for_its_icon() {
    let rows = [row(1, "", "data:text/html,hi"), row(2, "", "about:blank")];
    let drawn = draw(&rows, 0, 0, SIZE);
    let lines = lines(&drawn.text);
    assert!(lines[0].starts_with("D "), "{:?}", lines[0]);
    assert!(lines[1].starts_with("A "), "{:?}", lines[1]);
}

#[test]
fn a_row_with_an_icon_leaves_its_cells_blank_for_it() {
    let mut rows = [
        row(1, "Docs", "https://docs.rs/regex"),
        row(2, "Example", "https://example.com/"),
    ];
    rows[0].icon = Some(Icon(PaneImage {
        id: 1,
        version: 1,
        keep: false,
        width: 1,
        height: 1,
        pixels: std::sync::Arc::from(vec![0, 0, 0, 255]),
    }));
    let drawn = draw(&rows, 1, 0, SIZE);
    let lines = lines(&drawn.text);
    assert_eq!(lines[0], "   Docs     https://docs.rs/regex");
    assert_eq!(lines[1], "E  Example  https://example.com/");
}

#[test]
fn every_page_s_list_names_each_group_once_and_a_page_s_other_sides() {
    let rows = [
        grouped(1, "A", "fix login", &[]),
        grouped(2, "B", "fix login", &["spaces off"]),
        grouped(3, "C", "spaces off", &[]),
    ];
    let size = Size {
        columns: 60,
        rows: 8,
    };
    assert_eq!(
        rows_shown(&rows, size),
        6,
        "a line for each of the two groups"
    );
    assert_eq!(
        lines_of(&rows, 0, 4),
        [None, Some(0), Some(1), None, Some(2)]
    );
    let drawn = draw(&rows, 2, 0, size);
    let written = lines(&drawn.text);
    assert_eq!(written[0], "fix login");
    assert!(written[1].starts_with("1  A"), "{}", written[1]);
    assert!(written[2].ends_with("also spaces off"), "{}", written[2]);
    assert_eq!(written[3], "spaces off");
    assert!(written[4].starts_with("1  C"), "{}", written[4]);
    assert_eq!(drawn.cursor, drawn.text.find("1  C").unwrap());
    // Scrolled past a group's first row, its name is written again at the top.
    assert_eq!(lines_of(&rows, 1, 4), [None, Some(1), None, Some(2)]);
    let drawn = draw(&rows, 2, 1, size);
    assert_eq!(lines(&drawn.text)[0], "fix login");
}
