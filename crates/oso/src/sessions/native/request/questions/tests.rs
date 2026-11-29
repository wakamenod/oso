//! A question's reading, its bounds, its block, and its answer as the person gives it (ADR 0182,
//! "Questions").
//!
//! Must not depend on: the app; the tests give what the call says.

use serde_json::{Value, json};

use super::*;
use crate::sessions::native::render::Face;
use crate::sessions::native::request::body::Hidden;
use crate::sessions::native::request::body::MAX_LINES;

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
    read(Some(input)).map(|(questions, _)| questions.asked().to_vec())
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

/// The block of the question of `input`, of `of`.
fn block_of(input: &Value) -> Vec<Block> {
    read(Some(input)).unwrap().1
}

#[test]
fn a_questions_block_has_its_header_text_and_numbered_options() {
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
    let blocks = block_of(&input);
    let body = blocks[0].body();
    let wanted = "  Scope\n  Which part?\n  Of all\n1 The whole workspace\n  Every crate\n  \
                  the tests too\n2 Only oso-core\n";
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
    let places = blocks[0].asked().unwrap();
    let question = &body.text[places.question.clone()];
    assert_eq!(question, "  Scope\n  Which part?\n  Of all\n");
    let options: Vec<&str> = (places.options.iter())
        .map(|range| &body.text[range.clone()])
        .collect();
    let first = "1 The whole workspace\n  Every crate\n  the tests too\n";
    assert_eq!(options, [first, "2 Only oso-core\n"]);
    // One block a question, each its place among them.
    assert_eq!(blocks[1].body().text, "  Lang?\n1 Rust\n");
    let words = |block: &Block| {
        let title = block.title((1, 2), 60).text;
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    assert_eq!(words(&blocks[0]), "⚠ Claude asks 1/2 1 of 2");
    assert_eq!(words(&blocks[1]), "⚠ Claude asks 2/2 1 of 2");
    let one = block_of(&json!({"questions": [{"question": "Q", "options": [{"label": "a"}]}]}));
    assert_eq!(one[0].title((1, 1), 60).text.trim_end(), "⚠ Claude asks");
    assert!(blocks[0].asked().is_some() && one[0].hidden() == Hidden::Nothing);
    assert!(block(&json!({"command": "ls"})).asked().is_none());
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
    let blocks = block_of(&input);
    let body = &blocks[0].body().text;
    let wanted = "  ⚠ Claude asks\n  1 Yes\n  ◌\u{301}x\n\n1 ◌\u{301}a\n  2 No\n\n2 b\t\n\\ \
                  white space at its end\n";
    assert_eq!(body, wanted);
}

/// Each question and its answer, once all are answered.
fn answers(questions: &Questions) -> Vec<(String, String)> {
    let answered = questions.answered().unwrap();
    (answered.into_iter())
        .map(|answered| (answered.question, answered.answer))
        .collect()
}

/// Questions of `asked`, answered as the person goes.
fn questions(asked: Vec<Asked>) -> Questions {
    Questions::new(asked)
}

#[test]
fn the_mark_moves_through_the_options_to_the_input() {
    let mut questions = questions(vec![asked("Q", &["a", "b", "c"], false)]);
    assert_eq!(questions.mark(), Mark::Option(0));
    assert!(!questions.move_mark(-1));
    assert!(questions.move_mark(2));
    assert_eq!(questions.mark(), Mark::Option(2));
    assert!(questions.move_mark(1));
    assert_eq!(questions.mark(), Mark::Input);
    assert!(!questions.move_mark(5));
    assert!(questions.move_mark(-1));
    assert_eq!(questions.mark(), Mark::Option(2));
    assert!(questions.move_mark(-9));
    assert_eq!(questions.mark(), Mark::Option(0));
    assert!(questions.move_mark(isize::MAX));
    assert_eq!(questions.mark(), Mark::Input);
    assert!(questions.move_mark(isize::MIN));
    assert_eq!(questions.mark(), Mark::Option(0));
    assert!(questions.mark_input() && !questions.mark_input());
    assert_eq!(questions.mark(), Mark::Input);
}

#[test]
fn ret_takes_the_marked_option_and_the_next_question_starts_at_its_first() {
    let mut questions = questions(vec![
        asked("Q1", &["a", "b"], false),
        asked("Q2", &["c", "d"], false),
    ]);
    assert_eq!(questions.place(), (1, 2));
    questions.move_mark(1);
    assert_eq!(questions.take(), Step::Next);
    assert_eq!(
        (questions.place(), questions.mark()),
        ((2, 2), Mark::Option(0))
    );
    questions.mark_input();
    // On the input, `RET` breaks the line: it takes nothing.
    assert_eq!(questions.take(), Step::Nothing);
    questions.move_mark(-1);
    assert_eq!(questions.take(), Step::Done);
    let answers = answers(&questions);
    let wanted = [("Q1", "b"), ("Q2", "d")].map(|(q, a)| (q.to_owned(), a.to_owned()));
    assert_eq!(answers, wanted);
    assert_eq!(questions.take(), Step::Nothing);
    // All answered, the place is the last one's.
    assert_eq!(questions.place(), (2, 2));
}

#[test]
fn tab_marks_and_ret_gives_those_marked_in_their_order() {
    let mut questions = questions(vec![asked("Q", &["a", "b", "c"], true)]);
    assert_eq!(questions.take(), Step::Unmarked);
    questions.move_mark(2);
    assert_eq!(questions.toggle(), Step::Toggled);
    questions.move_mark(-2);
    assert_eq!(questions.toggle(), Step::Toggled);
    assert!(questions.marked(0) && !questions.marked(1) && questions.marked(2));
    assert_eq!(questions.marked_count(), 2);
    questions.move_mark(2);
    assert_eq!(questions.toggle(), Step::Toggled);
    questions.move_mark(-1);
    assert_eq!(questions.toggle(), Step::Toggled);
    questions.mark_input();
    assert_eq!(questions.toggle(), Step::Nothing);
    questions.move_mark(-1);
    assert_eq!(questions.take(), Step::Done);
    let answers = answers(&questions);
    assert_eq!(answers, [("Q".to_owned(), "a, b".to_owned())]);
    // A question that takes one marks nothing.
    let mut one = self::questions(vec![asked("Q", &["a"], false)]);
    assert_eq!(one.toggle(), Step::Nothing);
}

#[test]
fn an_own_answer_is_given_from_the_input_alone() {
    let mut questions = questions(vec![asked("Q", &["a", "b"], true)]);
    questions.toggle();
    // On an option, `C-c C-c` gives nothing.
    assert_eq!(questions.give(" mine "), Step::Nothing);
    questions.mark_input();
    assert_eq!(questions.give(" \n "), Step::Blank);
    // Those marked are not given.
    assert_eq!(questions.give("mine\nand more\n"), Step::Done);
    let answers = answers(&questions);
    assert_eq!(answers, [("Q".to_owned(), "mine\nand more".to_owned())]);
}

#[test]
fn the_history_of_own_answers_is_bounded_and_holds_no_secret() {
    let mut history = History::default();
    assert!(history.keep("first", false));
    assert!(!history.keep("first", false));
    assert!(!history.keep("  \n", false));
    assert!(!history.keep("a key", true));
    assert!(!history.keep(&"x".repeat(MAX_KEPT_TEXT + 1), false));
    assert!(history.keep("second", false));
    assert_eq!(
        (history.back(0), history.back(1), history.back(2)),
        (Some("second"), Some("first"), None)
    );
    for n in 0..MAX_KEPT * 2 {
        history.keep(&format!("{n}"), false);
    }
    assert_eq!(history.len(), MAX_KEPT);
    let newest = format!("{}", MAX_KEPT * 2 - 1);
    assert_eq!(history.back(0), Some(newest.as_str()));
}

/// One question at a time: as each is answered, the block shown is the next one's, read anew, and its
/// title, fixed in the block, says the place the questions are at (ADR 0182, R2a's one title source).
#[test]
fn the_block_shown_is_always_the_question_answered_now() {
    let input = input(&[("One?", &["A", "B"]), ("Two?", &["C"]), ("Three?", &["D"])]);
    let (questions, blocks) = read(Some(&input)).unwrap();
    let mut asking = Asking::new(questions, blocks).unwrap();
    let title = |asking: &Asking| asking.request().block.title((1, 1), 80).text;
    assert!(
        title(&asking).contains("Claude asks 1/3"),
        "{}",
        title(&asking)
    );
    assert!(!asking.request().reading.shown_read());
    // A mark's move is no answer: the block stays.
    assert_eq!(
        asking.step(|questions| match questions.move_mark(1) {
            true => Step::Toggled,
            false => Step::Nothing,
        }),
        Step::Toggled
    );
    assert!(title(&asking).contains("1/3"));
    assert_eq!(asking.step(Questions::take), Step::Next);
    assert_eq!(asking.questions().place(), (2, 3));
    assert!(
        title(&asking).contains("Claude asks 2/3"),
        "{}",
        title(&asking)
    );
    assert!(asking.request().block.body().text.contains("Two?"));
    assert_eq!(asking.step(Questions::take), Step::Next);
    assert!(title(&asking).contains("Claude asks 3/3"));
    assert_eq!(asking.step(Questions::take), Step::Done);
    let answered = asking.questions().answered().unwrap();
    let answers: Vec<&str> = answered.iter().map(|one| one.answer.as_str()).collect();
    assert_eq!(answers, ["B", "C", "D"]);
}

/// `M-p` walks back from the newest, one at a time, and `M-n` forward to what the input held.
#[test]
fn the_history_is_walked_back_and_forth() {
    let mut history = History::default();
    assert_eq!(
        history.walk(None, 1),
        Walked::Edge("No own answer given yet")
    );
    for text in ["first", "second", "third"] {
        assert!(history.keep(text, false));
    }
    assert_eq!(history.walk(None, -1), Walked::Edge("No later own answer"));
    assert_eq!(history.walk(None, 1), Walked::To(0));
    assert_eq!(history.back(0), Some("third"));
    assert_eq!(
        history.walk(Some(0), 1),
        Walked::To(1),
        "M-p goes further back"
    );
    assert_eq!(history.walk(Some(1), 1), Walked::To(2));
    assert_eq!(
        history.walk(Some(2), 1),
        Walked::Edge("No earlier own answer")
    );
    assert_eq!(
        history.walk(Some(2), -1),
        Walked::To(1),
        "M-n comes forward"
    );
    assert_eq!(history.walk(Some(0), -1), Walked::Before);
    assert_eq!(history.walk(None, 2), Walked::To(1), "a count");
}
