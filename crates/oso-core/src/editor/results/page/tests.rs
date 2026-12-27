//! Tests of a list of results' text (ADR 0368): its rows, its first line, long lines, and which
//! line of the text leads where.
//!
//! Must not depend on: threads or the file system.

use super::*;

/// The line `line` of `path`, holding `text`, as a search for `needle` finds it.
fn line(path: &str, line: usize, text: &str) -> ResultLine {
    let at = text.find("needle").unwrap_or(0);
    ResultLine::new(path.into(), line, text.as_bytes(), at..at + 6, false)
}

fn page(input: Option<&str>, lines: Vec<ResultLine>, cut: bool) -> ResultsPage {
    let heading = ResultsHeading {
        input,
        project: "oso",
        cut,
        places: None,
    };
    ResultsPage::new(&heading, lines, &LineQuery::parse("needle"))
}

fn text(page: &ResultsPage) -> String {
    page.text.snapshot.text().to_string()
}

fn at(path: &str, line: usize, column: usize) -> ResultPlace {
    ResultPlace {
        path: path.into(),
        line,
        column,
    }
}

#[test]
fn lines_stand_under_their_files_in_order_and_their_texts_start_in_one_column() {
    let lines = vec![
        line("src/b.rs", 1207, "needle();"),
        line("src/a.rs", 42, "    let x = needle;"),
        line("src/b.rs", 9, "// needle"),
    ];
    let page = page(Some("needle"), lines, false);
    assert_eq!(
        text(&page),
        "3 lines in 2 files for \"needle\" in oso\n\
         \n\
         src/a.rs\n\
         \x20   42      let x = needle;\n\
         \n\
         src/b.rs\n\
         \x20    9  // needle\n\
         \x20 1207  needle();"
    );
}

#[test]
fn matches_paths_and_numbers_have_their_faces() {
    let page = page(Some("needle"), vec![line("a", 1, "a needle b")], false);
    let text = text(&page);
    let face = |what: &str| page.highlights.at(text.rfind(what).unwrap());
    assert_eq!(page.highlights.len(), text.len());
    assert_eq!(face("needle b"), Some(Highlight::Match));
    assert_eq!(face(" b"), None);
    assert_eq!(face("1  "), Some(Highlight::GitDetail));
    assert_eq!(face("a\n"), Some(Highlight::GitSectionHeading));
    assert_eq!(page.highlights.at(0), Some(Highlight::GitDetail));
}

#[test]
fn the_first_line_counts_and_says_what_was_left_out() {
    let one = page(Some("needle"), vec![line("a", 1, "needle")], true);
    assert!(
        text(&one)
            .starts_with("1 line in 1 file for \"needle\" in oso; not everything was searched\n")
    );
    assert_eq!(
        text(&page(Some("a\u{7}b"), Vec::new(), false)),
        "No lines for \"a\u{FFFD}b\" in oso"
    );
    assert_eq!(
        text(&page(None, Vec::new(), false)),
        "No lines for what was typed in oso"
    );
}

#[test]
fn each_line_leads_to_its_place_and_a_heading_to_its_files_first() {
    let lines = vec![
        line("a", 3, "é needle"),
        line("a", 8, "needle"),
        line("b", 1, "needle"),
    ];
    let rows = page(None, lines, false).rows;
    // 0 the first line, 1 empty, 2 `a`, 3 and 4 its rows, 5 empty, 6 `b`, 7 its row.
    let places: Vec<_> = (0..9).map(|row| rows.place(row)).collect();
    let (first, second, third) = (at("a", 3, 2), at("a", 8, 0), at("b", 1, 0));
    assert_eq!(
        places,
        [
            None,
            None,
            Some(first.clone()),
            Some(first),
            Some(second),
            None,
            Some(third.clone()),
            Some(third),
            None
        ]
    );
}

#[test]
fn moving_by_files_goes_to_a_files_first_line_and_stops_at_the_ends() {
    let lines = vec![
        line("a", 3, "needle"),
        line("a", 8, "needle"),
        line("b", 1, "needle"),
    ];
    let page = page(None, lines, false);
    let text = page.text.snapshot.text().clone();
    let row = |found: Option<usize>| found.map(|start| text.offset_to_point(start).row);
    let rows = &page.rows;
    assert_eq!(row(rows.file_from(&text, 0, 1)), Some(3));
    assert_eq!(row(rows.file_from(&text, 0, 2)), Some(7));
    assert_eq!(row(rows.file_from(&text, 4, 1)), Some(7));
    assert_eq!(row(rows.file_from(&text, 7, -1)), Some(3));
    assert_eq!(row(rows.file_from(&text, 4, -1)), None);
    assert_eq!(row(rows.file_from(&text, 0, -1)), None);
    assert_eq!(row(rows.file_from(&text, 7, 1)), None);
    assert_eq!(row(rows.file_from(&text, 7, isize::MIN)), None);
    assert_eq!(row(rows.file_from(&text, 7, isize::MAX)), None);
}

#[test]
fn the_nearest_line_is_the_same_one_or_the_next_in_its_file_or_its_last() {
    let lines = vec![line("a", 3, "needle"), line("a", 8, "needle")];
    let page = page(None, lines, false);
    let text = page.text.snapshot.text().clone();
    let near = |path: &str, line| {
        (page.rows.nearest(&text, &at(path, line, 0))).map(|start| text.offset_to_point(start).row)
    };
    assert_eq!(near("a", 3), Some(3));
    assert_eq!(near("a", 5), Some(4));
    assert_eq!(near("a", 9), Some(4));
    assert_eq!(near("b", 3), None);
}

#[test]
fn a_long_line_shows_the_part_around_its_match_cut_at_characters() {
    let whole = "x".repeat(MAX_RESULT_LINE - 6) + "needle";
    let shown = |text: &str| line("a", 1, text).text.unwrap();
    assert_eq!(*shown(&whole), *whole);
    // The match is within what a line shows from its start.
    let ends = shown(&(whole.clone() + "yz"));
    assert!(ends.ends_with("needle…") && ends.starts_with('x'), "{ends}");
    // And past it.
    let far = "é".repeat(MAX_RESULT_LINE) + "needle" + &"z".repeat(MAX_RESULT_LINE);
    let cut = shown(&far);
    assert!(cut.starts_with("…é") && cut.ends_with("z…") && cut.contains("éneedlez"));
    assert!(cut.len() <= MAX_RESULT_LINE + 6);
    assert!(!cut.contains(char::REPLACEMENT_CHARACTER));
    // The column is the file's, not the shown part's.
    assert_eq!(line("a", 1, &far).column, MAX_RESULT_LINE);
}

#[test]
fn a_byte_order_mark_is_left_out_and_an_invalid_byte_is_one_character() {
    let marked = ResultLine::new("a".into(), 1, b"\xEF\xBB\xBFa needle", 5..11, false);
    assert_eq!(
        (marked.text.as_deref(), marked.column),
        (Some("a needle"), 2)
    );
    let invalid = ResultLine::new("a".into(), 2, b"\xFF\xFE needle", 3..9, false);
    assert_eq!(
        (invalid.text.as_deref(), invalid.column),
        (Some("\u{FFFD}\u{FFFD} needle"), 3)
    );
}

#[test]
fn a_file_that_may_hold_secrets_shows_its_line_and_no_text() {
    let secret = ResultLine::new(".env".into(), 4, b"KEY=needle", 4..10, true);
    assert_eq!(secret.cost(), 0);
    let text = text(&page(None, vec![secret], false));
    assert!(text.ends_with(".env\n    4  may hold secrets"), "{text}");
}

#[test]
fn a_line_break_in_a_path_makes_no_line() {
    let page = page(None, vec![line("a\nb", 1, "needle")], false);
    assert!(text(&page).contains("\n\na\u{FFFD}b\n    1  needle"));
    assert_eq!(page.rows.place(3), Some(at("a\nb", 1, 0)));
}
