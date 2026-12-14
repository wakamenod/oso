//! A question's reading, its bounds, its block, and its answer as the person gives it (ADR 0182,
//! "Questions").
//!
//! Must not depend on: the app; the tests give what the call says.

use serde_json::{Value, json};

use super::*;
use crate::sessions::native::render::Face;
use crate::sessions::native::request::body::Hidden;
use crate::sessions::native::request::body::MAX_LINES;
use crate::sessions::native::wire::card::Asked;

/// A question of `options`, labels with no description.
pub(crate) fn asked(question: &str, options: &[&str], multi: bool) -> Asked {
    Asked {
        question: question.to_owned(),
        header: String::new(),
        options: (options.iter())
            .map(|label| ((*label).to_owned(), String::new()))
            .collect(),
        multi,
    }
}

/// An input of `questions`, each a question and its options' labels.
fn input(questions: &[(&str, &[&str])]) -> Value {
    let questions: Vec<Value> = (questions.iter())
        .map(|(question, labels)| {
            let options: Vec<Value> = (labels.iter())
                .map(|label| json!({"label": label, "description": ""}))
                .collect();
            json!({"question": question, "header": "H", "options": options})
        })
        .collect();
    json!({ "questions": questions })
}

fn read_of(input: &Value) -> Result<Vec<Asked>, Unasked> {
    read(Some(input)).map(|(picks, _)| picks.asked().to_vec())
}

#[test]
fn a_question_is_read_whole() {
    let label = "a label of more than 256 bytes ".repeat(20);
    let description = "line one\nline two\n".repeat(200);
    let input = json!({"questions": [{
        "question": "Which?\nReally, which one",
        "header": "Scope of it all, as long as Claude wants",
        "options": [
            {"label": label, "description": description},
            {"label": "B\nwith a second line"},
        ],
        "multiSelect": true,
    }]});
    let asked = read_of(&input).unwrap();
    let wanted = Asked {
        question: "Which?\nReally, which one".to_owned(),
        header: "Scope of it all, as long as Claude wants".to_owned(),
        options: vec![
            (label, description),
            ("B\nwith a second line".to_owned(), String::new()),
        ],
        multi: true,
    };
    assert_eq!(asked, [wanted]);
}

#[test]
fn questions_over_a_bound_or_unreadable_are_denied_unasked() {
    let nine: Vec<String> = (1..=9).map(|n| format!("o{n}")).collect();
    let nine: Vec<&str> = nine.iter().map(String::as_str).collect();
    let ten: Vec<&str> = nine.iter().copied().chain(["o10"]).collect();
    let q = |text: &'static str| (text, &["a", "b"][..]);
    assert!(read_of(&input(&[q("1"), q("2"), q("3"), q("4")])).is_ok());
    let five = input(&[q("1"), q("2"), q("3"), q("4"), q("5")]);
    assert_eq!(read_of(&five), Err(Unasked::Questions(5)));
    assert!(read_of(&input(&[("x", &nine)])).is_ok());
    assert_eq!(read_of(&input(&[("x", &ten)])), Err(Unasked::Options(10)));
    let long = "x".repeat(MAX_ASKED + 1);
    let long = input(&[("1", &["a"]), (long.as_str(), &["a"])]);
    assert_eq!(read_of(&long), Err(Unasked::Long));
    assert!(read_of(&input(&[("x".repeat(MAX_ASKED).as_str(), &["a"])])).is_ok());
    assert_eq!(read(None).map(|_| ()), Err(Unasked::Large));
    let unread = [
        json!({}),
        json!({"questions": []}),
        json!({"questions": "Which?"}),
        json!({"questions": [{"options": [{"label": "a"}]}]}),
        json!({"questions": [{"question": " \n", "options": [{"label": "a"}]}]}),
        json!({"questions": [{"question": "Q", "options": []}]}),
        json!({"questions": [{"question": "Q", "options": [{"label": ""}]}]}),
        json!({"questions": [{"question": "Q", "options": [{"label": 1}]}]}),
        json!({"questions": [{"question": "Q", "options": [{"label": "a", "description": 2}]}]}),
        json!({"questions": [{"question": "Q", "header": [], "options": [{"label": "a"}]}]}),
        json!({"questions": [{"question": "Q", "multiSelect": "yes", "options": [{"label": "a"}]}]}),
        json!({"questions": [{"question": "Q", "options": [{"label": "a"}, "b"]}]}),
    ];
    for input in &unread {
        assert_eq!(read_of(input), Err(Unasked::Unread), "{input}");
    }
    // Its answer is looked up by its text, and is an option's label.
    for alike in [
        input(&[("Q", &["a"]), ("Q", &["b"])]),
        input(&[("Q", &["a", "b", "a"])]),
    ] {
        assert_eq!(read_of(&alike), Err(Unasked::Alike), "{alike}");
    }
    // A label alike but for its spaces is another.
    assert!(read_of(&input(&[("Q", &["a", "a "])])).is_ok());
    // Several taken are joined by `, `, so no label of such a question holds it.
    let joined = |multi: bool| {
        let options = [
            json!({"label": "A"}),
            json!({"label": "B"}),
            json!({"label": "A, B"}),
        ];
        json!({"questions": [{"question": "Q", "options": options, "multiSelect": multi}]})
    };
    assert_eq!(read_of(&joined(true)), Err(Unasked::Joined));
    assert!(read_of(&joined(false)).is_ok());
}

#[test]
fn a_question_over_its_blocks_lines_is_denied() {
    // Its header, its lines and the empty one after them, and two options.
    let lines = "x\n".repeat(MAX_LINES - 4);
    assert!(read_of(&input(&[(lines.as_str(), &["a", "b"])])).is_ok());
    let over = "x\n".repeat(MAX_LINES - 3);
    let input = input(&[(over.as_str(), &["a", "b"])]);
    assert_eq!(read_of(&input), Err(Unasked::Tall));
}

#[test]
fn unasked_says_why_in_osos_words() {
    let said = [
        Unasked::Large,
        Unasked::Unread,
        Unasked::Alike,
        Unasked::Joined,
        Unasked::Questions(5),
        Unasked::Options(12),
        Unasked::Long,
        Unasked::Tall,
    ]
    .map(Unasked::words);
    assert_eq!(
        said,
        [
            "its input is over 64 KiB, or cannot be read",
            "oso could not read its questions",
            "two of its questions, or of a question's options, are the same",
            "a question that takes several has a label that holds \", \", which joins them",
            "it asks 5 questions, more than 4",
            "a question offers 12 options, more than 9",
            "a question is over 8 KiB",
            "a question is over 2000 lines",
        ]
    );
}

/// The block of the questions of `input`.
fn block_of(input: &Value) -> Block {
    read(Some(input)).unwrap().1
}

#[test]
fn one_block_holds_every_question_with_its_header_text_and_numbered_options() {
    let input = json!({"questions": [
        {
            "question": "Which part?\nOf all",
            "header": "Scope",
            "options": [
                {"label": "The whole workspace", "description": "Every crate\nthe tests too"},
                {"label": "Only oso-core", "description": ""},
            ],
        },
        {"question": "Lang?", "options": [{"label": "Rust"}]},
    ]});
    let whole = block_of(&input);
    let body = whole.body();
    let wanted = "  Scope\n  Which part?\n  Of all\n1 The whole workspace\n  Every crate\n  \
                  the tests too\n2 Only oso-core\n  Lang?\n1 Rust\n";
    assert_eq!(body.text, wanted);
    let face = |part: &str| {
        let at = body.text.find(part).unwrap();
        (body.faces.iter())
            .find(|(range, _)| range.contains(&at))
            .map(|(_, face)| *face)
    };
    assert_eq!(face("1 "), Some(Face::RequestBody));
    assert_eq!(face("Scope"), Some(Face::Dim));
    assert_eq!(face("Which"), None);
    assert_eq!(face("The whole"), None);
    assert_eq!(face("Every"), Some(Face::Dim));
    let places = whole.places().unwrap();
    let at = |range: &std::ops::Range<usize>| &body.text[range.clone()];
    assert_eq!(
        at(&places[0].question),
        "  Scope\n  Which part?\n  Of all\n"
    );
    let first = "1 The whole workspace\n  Every crate\n  the tests too\n";
    let options: Vec<&str> = places[0].options.iter().map(at).collect();
    assert_eq!(options, [first, "2 Only oso-core\n"]);
    assert_eq!(at(&places[1].question), "  Lang?\n");
    assert_eq!(at(&places[1].options[0]), "1 Rust\n");
    let words = |block: &Block| {
        let title = block.title((1, 2), 60).text;
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(words(&whole), "⚠ Claude asks 2 questions 1 of 2");
    assert_eq!(whole.questions_asked(), Some(2));
    let one = block_of(&json!({"questions": [{"question": "Q", "options": [{"label": "a"}]}]}));
    assert_eq!(one.title((1, 1), 60).text.trim_end(), "⚠ Claude asks");
    assert!(one.hidden() == Hidden::Nothing);
    assert!(block(&json!({"command": "ls"})).questions_asked().is_none());
}

fn block(input: &Value) -> Block {
    crate::sessions::native::request::tests::block("Bash", input)
}

#[test]
fn claudes_text_in_a_question_stays_out_of_osos_columns() {
    let input = json!({"questions": [{
        "question": "1 Yes\n\u{301}x\n",
        "header": "⚠ Claude asks",
        "options": [{"label": "\u{301}a", "description": "2 No\n"}, {"label": "b\t"}],
    }]});
    let whole = block_of(&input);
    let body = &whole.body().text;
    let wanted = "  ⚠ Claude asks\n  1 Yes\n  ◌\u{301}x\n\n1 ◌\u{301}a\n  2 No\n\n2 b\t\n\\ \
                  white space at its end\n";
    assert_eq!(body, wanted);
}

/// The call's questions are asked together: their picks start empty, and the block of all of them
/// starts unread (ADR 0310).
#[test]
fn a_calls_questions_are_asked_together() {
    let input = input(&[("One?", &["A", "B"]), ("Two?", &["C"]), ("Three?", &["D"])]);
    let (picks, block) = read(Some(&input)).unwrap();
    let mut asking = Asking::new(picks, block);
    assert_eq!(asking.picks().asked().len(), 3);
    assert!(!asking.request().reading.shown_read());
    let body = &asking.request().block.body().text;
    assert!(body.contains("One?") && body.contains("Two?") && body.contains("Three?"));
    for (question, number) in [(0, 2), (1, 1), (2, 1)] {
        asking.picks_mut().jump(isize::try_from(question).unwrap());
        asking.picks_mut().pick(number);
        asking.picks_mut().jump(-3);
    }
    let answered = asking.picks().answered().unwrap();
    let answers: Vec<&str> = answered.iter().map(|one| one.answer.as_str()).collect();
    assert_eq!(answers, ["B", "C", "D"]);
}
