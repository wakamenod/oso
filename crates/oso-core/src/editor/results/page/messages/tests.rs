//! Tests of what is said of a list's lines, and of editing around it (ADR 0368, step 7).
//!
//! Must not depend on: threads or the file system.

use super::*;
use crate::buffer::{EditError, ReadOnly};
use crate::editor::edit_tests::edit;
use crate::editor::results::{PlacesKind, ResultLine, ResultOutcome, ResultsHeading, ResultsPage};
use crate::project::LineQuery;

fn message(severity: Severity, text: &str) -> ListedMessage {
    ListedMessage::new(severity, text).unwrap()
}

fn line(path: &str, number: usize, text: &str, said: &[ListedMessage]) -> ResultLine {
    let mut line = ResultLine::new(path.into(), number, text.as_bytes(), 0..0, false);
    line.is_said(said.to_vec());
    line
}

fn page(lines: Vec<ResultLine>) -> ResultsPage {
    let heading = ResultsHeading {
        input: None,
        project: "oso",
        cut: false,
        places: Some((PlacesKind::Diagnostics, 0)),
    };
    ResultsPage::new(&heading, lines, &LineQuery::parse(""))
}

fn text(page: &ResultsPage) -> String {
    page.text.snapshot.text.to_string()
}

#[test]
fn what_is_said_stands_under_its_line_in_its_colour_and_leads_there() {
    let (error, warning) = (
        message(Severity::Error, "error: no `x`"),
        message(Severity::Warning, "warning: unused"),
    );
    let page = page(vec![
        line("a.rs", 3, "  x", &[error.clone(), warning, error]),
        line(
            "a.rs",
            12,
            "y",
            &[message(Severity::Information, "info: z")],
        ),
        line("b.rs", 1, "q", &[]),
    ]);
    assert_eq!(
        text(&page),
        "3 lines in 2 files with diagnostics in oso\n\n\
         a.rs\n    3    x\n       error: no `x`\n       warning: unused\n\
         \x20  12  y\n       info: z\n\n\
         b.rs\n    1  q"
    );
    let face = |what: &str| page.highlights.at(text(&page).find(what).unwrap());
    assert_eq!(face("error:"), Some(Highlight::ListedError));
    assert_eq!(face("warning:"), Some(Highlight::ListedWarning));
    assert_eq!(face("info:"), Some(Highlight::ListedInformation));
    let lines: Vec<Option<usize>> = (0..12)
        .map(|at| page.rows.place(at).map(|place| place.line))
        .collect();
    let (three, twelve, one) = (Some(3), Some(12), Some(1));
    assert_eq!(
        lines,
        [
            None, None, three, three, three, three, twelve, twelve, None, one, one, None
        ]
    );
}

#[test]
fn a_message_is_one_line_with_no_control_character_and_bounded() {
    let shown = |text: &str| ListedMessage::new(Severity::Error, text).map(|said| said.text);
    assert_eq!(
        shown("a\u{1b}[31m\tb\nmore").as_deref(),
        Some("a\u{fffd}[31m\u{fffd}b")
    );
    assert_eq!(shown("\r\n two \n").as_deref(), Some("two"));
    assert_eq!(shown(" \n "), None);
    let long = shown(&"é".repeat(MAX_ROW_BYTES)).unwrap();
    assert_eq!(&*long, format!("{}…", "é".repeat(MAX_ROW_BYTES / 2)));
    let said: Vec<ListedMessage> = (0..MESSAGES_SHOWN + 2)
        .map(|n| message(Severity::Error, &format!("m{n}")))
        .collect();
    let text = text(&page(vec![line("a.rs", 1, "x", &said)]));
    assert!(text.ends_with("       m4\n       and 2 more"), "{text}");
}

#[test]
fn ten_thousand_messages_of_one_line_are_kept_once_in_their_order() {
    let long = "x".repeat(MAX_ROW_BYTES - 8);
    let each: Vec<ListedMessage> = (0..10_000)
        .map(|n| message(Severity::Error, &format!("{long}{n}")))
        .collect();
    let twice = each.iter().chain(&each).cloned().collect();
    assert_eq!(kept(twice)[..], each[..]);
    let text = text(&page(vec![line("a.rs", 1, "x", &each)]));
    assert!(text.ends_with("       and 9995 more"));
}

#[test]
fn a_line_that_shows_no_text_shows_nothing_said_of_it() {
    let mut secret = ResultLine::new("k".into(), 1, b"KEY", 0..0, true);
    secret.is_said(vec![message(Severity::Error, "unexpected KEY")]);
    let text = text(&page(vec![secret]));
    assert!(text.ends_with("may hold secrets"), "{text}");
}

#[test]
fn a_reason_stands_after_what_is_said() {
    let mut refused = line("a.rs", 1, "x", &[message(Severity::Error, "bad")]);
    refused.came_to(ResultOutcome::Refused("moved"), "typed".into());
    let text = text(&page(vec![refused]));
    assert!(
        text.ends_with("!   1  x\n       bad\n       moved"),
        "{text}"
    );
}

#[test]
fn what_is_said_takes_no_typing_and_stays_once_the_lines_are_applied() {
    use crate::editor::results::applying::tests::{applied, listed_as};
    let said = |line: &mut ResultLine| {
        let text = format!("error: {}", line.number());
        line.is_said(vec![message(Severity::Error, &text)]);
    };
    let (mut editor, ids) = listed_as(&[("a.rs", "needle a\nx\ny\nneedle b\n")], said);
    let list = editor.window().buffer();
    let shown = |editor: &crate::editor::Editor| editor.buffer(list).unwrap().text().to_string();
    let before = shown(&editor);
    let at = |what: &str| before.find(what).unwrap();
    let refused = Err(EditError::ReadOnly(ReadOnly::Field));
    // In a message, a line and its message, and from one line's text over a message to the next's.
    for range in [
        at("error: 1") + 2..at("error: 1") + 4,
        at("needle a")..at("error: 1") + 8,
        at("needle a") + 3..at("needle b") + 3,
    ] {
        assert_eq!(editor.apply_edits(list, &[edit(range, "")]), refused);
    }
    let two = [
        edit(at("needle a")..at("needle a") + 6, "pin"),
        edit(at("needle b")..at("needle b") + 6, "pin"),
    ];
    editor.apply_edits(list, &two).unwrap();
    assert_eq!(shown(&editor), before.replace("needle ", "pin "));
    assert_eq!(editor.results_changed(), Ok(2));
    editor.undo().unwrap();
    assert_eq!(shown(&editor), before);
    editor.apply_edits(list, &two).unwrap();
    // One line stands no longer as it was found.
    let first = edit(0..8, "other");
    editor.apply_edits(ids[0], &[first]).unwrap();
    applied(&mut editor, &ids);
    assert_eq!(
        shown(&editor),
        "Changed 1 line in 1 file, 1 refused\n\n\
         a.rs\n!   1  pin a\n       error: 1\n       the line changed since the search\n\
         \u{2713}   4  pin b\n       error: 4"
    );
    assert_eq!(
        editor.buffer(ids[0]).unwrap().text().to_string(),
        "other\nx\ny\npin b\n"
    );
}
