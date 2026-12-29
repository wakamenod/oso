//! A call a space's orchestrator answered (ADR 0186): its row says who; and questions the
//! person answered (ADR 0182, "Answered"): their one row, which opens.
//!
//! Must not depend on: the editor or the UI; rows folded from lines of the stream.

use std::path::{Path, PathBuf};

use oso_core::minibuffer::cells_of;

use super::super::render::{Face, render};
use super::super::rows::{Answered, Kind, RowChange, Rows};
use super::{call, read, shown};
use crate::sessions::driver::event::ask::{MAX_ASKED, MAX_OPTIONS, MAX_QUESTIONS};
use crate::sessions::driver::event::call::MAX_INPUT;

/// A call the space's orchestrator allowed says who on its row (ADR 0186), as it runs and once
/// its result came, but not once it failed; one it denied says who too.
#[test]
fn a_call_the_orchestrator_answered_says_who_on_its_row() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let call = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"e","name":"Bash","input":{"command":"ls"}}]}}"#;
    read(&mut rows, call);
    assert_eq!(
        rows.allowed("e", "allowed by fix-login"),
        Some(RowChange::Changed(0))
    );
    assert!(
        shown(&rows).contains("· allowed by fix-login"),
        "{}",
        shown(&rows)
    );
    let done = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"e","content":"a.md"}]}}"#;
    read(&mut rows, done);
    assert!(
        shown(&rows).contains("· allowed by fix-login"),
        "{}",
        shown(&rows)
    );
    assert_eq!(rows.allowed("none", "allowed by x"), None);
    let other = r#"{"type":"assistant","message":{"id":"n","content":[{"type":"tool_use","id":"q","name":"Bash","input":{"command":"make"}}]}}"#;
    read(&mut rows, other);
    rows.allowed("q", "allowed by fix-login");
    let failed = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"q","is_error":true,"content":"no"}]}}"#;
    read(&mut rows, failed);
    assert!(
        shown(&rows).contains("Bash     error      make\n"),
        "{}",
        shown(&rows)
    );
    let third = r#"{"type":"assistant","message":{"id":"o","content":[{"type":"tool_use","id":"d","name":"Bash","input":{"command":"rm x"}}]}}"#;
    read(&mut rows, third);
    rows.denied("d", "by fix-login");
    assert!(
        shown(&rows).contains("Bash     denied     rm x · by fix-login"),
        "{}",
        shown(&rows)
    );
}

/// opencode asks about each call that a script makes, under the script's own: after one was refused the
/// script goes on, and its row says so (ADR 0341). One that ended keeps what it says.
#[test]
fn a_refused_call_that_goes_on_says_so_until_it_ends() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let call = r#"{"type":"assistant","message":{"id":"m","content":[{"type":"tool_use","id":"e","name":"Bash","input":{"command":"ls"}}]}}"#;
    read(&mut rows, call);
    assert_eq!(rows.goes_on("e"), None, "nothing was refused");
    rows.denied("e", "by the person");
    assert!(rows.waiting_call("e").is_none());
    assert_eq!(rows.goes_on("e"), Some(RowChange::Changed(0)));
    assert!(rows.waiting_call("e").is_some(), "it may be asked about");
    assert!(!shown(&rows).contains("denied"), "{}", shown(&rows));
    rows.denied("e", "by the person");
    let ended = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"e","is_error":true,"content":"no"}]}}"#;
    read(&mut rows, ended);
    assert_eq!(rows.goes_on("e"), None);
    assert!(shown(&rows).contains("denied"), "{}", shown(&rows));
}

/// What the person answered to a question, as their float gives it.
fn answer(header: &str, question: &str, options: &[(&str, &str)], said: &str) -> Answered {
    Answered {
        header: header.to_owned(),
        question: question.to_owned(),
        options: (options.iter())
            .map(|(label, about)| ((*label).to_owned(), (*about).to_owned()))
            .collect(),
        answer: said.to_owned(),
    }
}

/// A question's call and its result, the call answered as `answers` say.
fn answered_rows(answers: Vec<Answered>) -> Rows {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let input = serde_json::json!({"questions": [{"question": "Which part?", "header": "Scope"}]});
    read(&mut rows, &call("m", "q", "AskUserQuestion", &input));
    assert_eq!(rows.answered("q", answers), Some(RowChange::Changed(0)));
    assert_eq!(rows.answered("none", Vec::new()), None);
    let result = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"q","content":"User has answered your questions: \"Which part?\"=\"The whole workspace\". You can now continue."}]}}"#;
    read(&mut rows, result);
    rows
}

fn two_answers() -> Vec<Answered> {
    vec![
        answer(
            "Scope",
            "Which part should change?",
            &[
                ("The whole workspace", "Every crate\nin it"),
                ("Only oso-core", ""),
            ],
            "The whole workspace",
        ),
        answer(
            "Lang",
            "In which language?",
            &[("Rust", ""), ("C", "")],
            "Rust",
        ),
    ]
}

/// An answered question is one row (ADR 0182, "Answered"): each question's header and its
/// answer, joined, as Q5 (a) has it; `TAB` opens it on each whole question, its options and
/// the answer, Claude's and the person's words after oso's marks, never in their columns.
#[test]
fn an_answered_question_is_one_row_that_tab_opens() {
    let mut rows = answered_rows(two_answers());
    assert_eq!(
        shown(&rows),
        "▸ ? AskUserQuestion     Scope → The whole workspace · Lang → Rust\n"
    );
    rows.toggle(0, None);
    assert_eq!(
        shown(&rows),
        "▾ ? AskUserQuestion     Scope → The whole workspace · Lang → Rust\n\
         \x20      Scope\n\
         \x20      Which part should change?\n\
         \x20   1  The whole workspace\n\
         \x20      Every crate\n\
         \x20      in it\n\
         \x20   2  Only oso-core\n\
         \x20   →  The whole workspace\n\
         \x20      Lang\n\
         \x20      In which language?\n\
         \x20   1  Rust\n\
         \x20   2  C\n\
         \x20   →  Rust\n"
    );
    // oso's marks are not in the faces of Claude's words, which are dim.
    let drawn = render(&rows.rows()[0], Path::new("/w"), 80);
    let face_at = |what: &str| {
        let at = drawn.text.find(what).unwrap();
        (drawn.faces.iter())
            .find(|(range, _)| range.contains(&at))
            .map(|(_, face)| *face)
    };
    assert_eq!(face_at("Which part"), Some(Face::Dim));
    assert_eq!(face_at("Every crate"), Some(Face::Dim));
    assert_ne!(face_at("1  The"), Some(Face::Dim));
    assert_ne!(face_at("→  Rust"), Some(Face::Dim));
}

/// A question with no header shows the start of its text; the person's own words, of several
/// lines, are on one.
#[test]
fn a_question_with_no_header_shows_its_text() {
    let rows = answered_rows(vec![answer(
        "",
        "Which one\nshould go?",
        &[("A", "")],
        "Neither:\nboth stay",
    )]);
    assert_eq!(
        shown(&rows),
        "▸ ? AskUserQuestion     Which one should go? → Neither: both stay\n"
    );
}

/// The row is cut at its window's width, `…` saying so, and holds its marks, whatever the
/// width.
#[test]
fn an_answered_row_is_cut_at_its_width() {
    let rows = answered_rows(two_answers());
    let row = &rows.rows()[0];
    let line = |width| render(row, Path::new("/w"), width).text;
    assert_eq!(
        line(60),
        "▸ ? AskUserQuestion     Scope → The whole workspace · Lang …\n"
    );
    assert_eq!(cells_of(line(60).trim_end()), 60);
    for width in [0, 10, 19, 20, 22, 23, 24, 40, 61, 62, 63] {
        let text = line(width);
        let first = text.lines().next().unwrap();
        assert!(first.starts_with("▸ ? AskUserQuestion"), "{width}: {first}");
        assert!(
            cells_of(first) <= width.max(cells_of("▸ ? AskUserQuestion")),
            "{width}: {first}"
        );
    }
    assert_eq!(line(200), line(80));
}

/// What a row's one line shows of Claude's and the person's words is escaped as any row's: no
/// control character, no line break.
#[test]
fn an_answered_row_escapes_its_words() {
    let rows = answered_rows(vec![answer(
        "Sc\u{1b}[31mope\r\n",
        "q",
        &[("A", "")],
        "x\u{7}\ty\n\nz",
    )]);
    let text = shown(&rows);
    assert_eq!(text, "▸ ? AskUserQuestion     Sc [31mope → x y z\n");
}

/// The row keeps what was asked within the request's bounds and each answer within a
/// question's, however much it is given.
#[test]
fn an_answered_row_keeps_its_words_bounded() {
    let big = "w".repeat(70 << 10);
    let option = (big.as_str(), big.as_str());
    let many = std::iter::once(answer("", "q", &[("A", ""); MAX_OPTIONS + 3], "A"));
    let many: Vec<Answered> = many
        .chain((0..MAX_QUESTIONS + 3).map(|_| answer(&big, &big, &[option; 2], &big)))
        .collect();
    let mut rows = answered_rows(many);
    rows.toggle(0, None);
    let Kind::Tools(tools) = &rows.rows()[0].kind else {
        panic!("a call's row");
    };
    let kept = tools[0].answered.as_deref().unwrap();
    assert_eq!(kept.len(), MAX_QUESTIONS);
    assert_eq!(kept[0].options.len(), MAX_OPTIONS);
    let asked: usize = (kept.iter())
        .map(|asked| {
            let options: usize = (asked.options.iter()).map(|(l, d)| l.len() + d.len()).sum();
            asked.header.len() + asked.question.len() + options
        })
        .sum();
    assert!(asked <= MAX_INPUT, "{asked}");
    assert!(
        kept.iter().all(|asked| asked.answer.len() <= MAX_ASKED + 4),
        "an answer is cut"
    );
    assert!(shown(&rows).len() < 2 * (MAX_INPUT + MAX_QUESTIONS * MAX_ASKED));
}
