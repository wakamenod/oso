//! The list of the open pages as text: a row a page with its icon's letter, its title, its
//! address and its marks, a site's text cleaned and cut to its column, and only the rows that
//! fit, between how many are hidden above and below.
//!
//! Must not depend on: the app or CEF; rows in, text out.

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::Editor;

use oso_render::PaneImage;

use super::rows::Drawn;
use super::screen::Line::{Above, Below, Heading, Row as Shows};
use super::{Icon, Look, Row, Shown, Whose, screen_of, starts_group};
use crate::sessions::spaces::AreaSide;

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
        side: None,
        group: None,
        also: Vec::new(),
        refused: Vec::new(),
        quiet: false,
    }
}

/// A row of the list of every page, in `group`, also of `also`.
fn grouped(n: u64, title: &str, group: (usize, &str), also: &[&str]) -> Row {
    Row {
        side: Some(AreaSide::Plain),
        group: Some((group.0, group.1.to_owned())),
        also: also.iter().map(|name| (*name).to_owned()).collect(),
        ..row(n, title, "http://127.0.0.1/")
    }
}

/// A float's columns and rows.
const SIZE: (usize, usize) = (60, 6);

/// `rows` from row `top` in a float of `size`, `chosen` marked.
fn draw(rows: &[Row], chosen: usize, top: usize, (columns, height): (usize, usize)) -> Drawn {
    let starts = |at: usize| starts_group(rows, at);
    let lines = screen_of(rows, height, &starts).lines(top);
    super::draw(rows, chosen, (&lines, columns), None)
}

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
    let written = lines(&drawn.text);
    assert_eq!(written.len(), 6, "pages 5 to 9, the last");
    assert_eq!(written[0], "↑ 5 more rows");
    assert!(written[1].starts_with("A  Page 5"));
    assert!(written[5].starts_with("A  Page 9"));
    assert!(drawn.text[drawn.cursor..].starts_with("A  Page 7"));
    let drawn = draw(&rows, 2, 0, SIZE);
    let written = lines(&drawn.text);
    assert_eq!((written.len(), written[5]), (6, "↓ 5 more rows"));
    let more = drawn.text.find('↓').unwrap();
    assert!(drawn.looks.contains(&(more..drawn.text.len(), Look::Quiet)));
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
fn every_page_s_list_has_a_page_under_each_of_its_sides() {
    let (login, off) = ((0, "fix login"), (1, "spaces off"));
    let rows = [
        grouped(1, "A", login, &[]),
        grouped(2, "B", login, &["spaces off"]),
        grouped(2, "B", off, &["fix login"]),
        grouped(3, "C", off, &[]),
    ];
    let starts = |at: usize| starts_group(&rows, at);
    let screen = screen_of(&rows, 8, &starts);
    let whole = [
        Heading(0),
        Shows(0),
        Shows(1),
        Heading(2),
        Shows(2),
        Shows(3),
    ];
    assert_eq!(screen.lines(0), whole);
    let drawn = draw(&rows, 3, 0, (60, 8));
    let written = lines(&drawn.text);
    assert_eq!((written[0], written[3]), ("fix login", "spaces off"));
    assert!(written[1].starts_with("1  A"), "{}", written[1]);
    assert!(written[2].ends_with("also spaces off"), "{}", written[2]);
    assert!(written[4].ends_with("also fix login"), "{}", written[4]);
    assert_eq!(drawn.cursor, drawn.text.find("1  C").unwrap());
    // Scrolled past a group's first row, its name is written again below the count.
    let short = screen_of(&rows, 4, &starts);
    assert_eq!(short.lines(1), [Above(1), Heading(1), Shows(1), Below(2)]);
}

#[test]
fn two_spaces_of_one_name_are_two_groups() {
    let rows = [
        grouped(1, "A", (0, "maps"), &[]),
        grouped(2, "B", (1, "maps"), &[]),
    ];
    let drawn = draw(&rows, 0, 0, SIZE);
    let headings = lines(&drawn.text)
        .into_iter()
        .filter(|line| *line == "maps");
    assert_eq!(headings.count(), 2);
}

#[test]
fn a_page_s_other_sides_are_cut_to_24_cells() {
    let others = ["a space with a long name", "another"];
    let rows = [grouped(1, "A", (0, "maps"), &others)];
    let drawn = draw(&rows, 0, 0, SIZE);
    let first = lines(&drawn.text)[1];
    let note = &first[first.find("also ").unwrap()..];
    assert_eq!((note.chars().count(), note.chars().last()), (24, Some('…')));
}
