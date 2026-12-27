//! A question's reading, its bounds, its block, and its answer as the person gives it (ADR 0182,
//! "Questions").
//!
//! Must not depend on: the app; the tests give what the call says.

use serde_json::{Value, json};

use super::*;
use crate::sessions::driver::event::ask::{Choices, Of, Part, Shown};
use crate::sessions::native::render::Rendered;
use crate::sessions::native::request::body::Hidden;
use crate::sessions::native::request::body::MAX_LINES;

/// A question of `options`, labels with no description.
pub(crate) fn asked(question: &str, options: &[&str], multi: bool) -> Choices {
    Choices {
        question: question.to_owned(),
        header: String::new(),
        options: (options.iter())
            .map(|label| ((*label).to_owned(), String::new()))
            .collect(),
        multi,
        others: Vec::new(),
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

fn read_of(input: &Value) -> Result<Vec<Choices>, Unasked> {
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
    let wanted = Choices {
        question: "Which?\nReally, which one".to_owned(),
        header: "Scope of it all, as long as Claude wants".to_owned(),
        options: vec![
            (label, description),
            ("B\nwith a second line".to_owned(), String::new()),
        ],
        multi: true,
        others: Vec::new(),
    };
    assert_eq!(asked, [wanted]);
}

#[test]
fn questions_over_a_bound_or_unreadable_are_denied_unasked() {
    let names: Vec<String> = (0..=MAX_OPTIONS).map(|n| format!("o{n}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let asks = |count: usize| {
        let asked: Vec<(&str, &[&str])> = names[..count]
            .iter()
            .map(|name| (*name, &["a", "b"][..]))
            .collect();
        read_of(&input(&asked))
    };
    assert_eq!(asks(MAX_QUESTIONS).unwrap().len(), MAX_QUESTIONS);
    assert_eq!(asks(MAX_QUESTIONS + 1), Err(Unasked::Questions(33)));
    let offers = |count: usize| read_of(&input(&[("x", &names[..count])]));
    assert_eq!(offers(MAX_OPTIONS).unwrap()[0].options.len(), MAX_OPTIONS);
    assert_eq!(offers(MAX_OPTIONS + 1), Err(Unasked::Options(100)));
    // None is asked in the person's own words, and a text has no bound but the whole request's.
    assert_eq!(offers(0).unwrap()[0].options, []);
    let long = "x".repeat(MAX_INPUT / 2);
    let asked = read_of(&input(&[(long.as_str(), &[long.as_str()])])).unwrap();
    assert_eq!((&asked[0].question, &asked[0].options[0].0), (&long, &long));
    assert_eq!(read(None).map(|_| ()), Err(Unasked::Large));
    let unread = [
        json!({}),
        json!({"questions": []}),
        json!({"questions": "Which?"}),
        json!({"questions": [{"options": [{"label": "a"}]}]}),
        json!({"questions": [{"question": " \n", "options": [{"label": "a"}]}]}),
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

/// What a question's request gives beside what is asked: every field that holds something, of an option, a
/// question or the request, but Claude's own answers and notes on them, which
/// are never sent.
#[test]
fn every_other_field_that_holds_something_is_read() {
    let input = json!({
        "questions": [
            {"question": "One?", "options": [{"label": "a", "preview": "x\ny", "none": null}]},
            {
                "question": "Two?",
                "options": [{"label": "a"}, {"label": "b", "n": 0}],
                "multi": true,
                "no": [],
            },
        ],
        "answers": {"One?": "a"},
        "annotations": {"One?": {"notes": "n"}},
        "metadata": {"source": "s"},
        "empty": {},
    });
    let asked = read_of(&input).unwrap();
    let field = |name: &str, value: Shown| Part::Field(name.to_owned(), value);
    let json = |text: &str| Shown::Json(text.to_owned());
    let preview = field("preview", Shown::Text("x\ny".to_owned()));
    assert_eq!(asked[0].others, [(Of::Option(0), preview)]);
    assert_eq!(
        asked[1].others,
        [
            (Of::Question, field("multi", json("true"))),
            (Of::Option(1), field("n", json("0"))),
            (
                Of::Request,
                field("metadata", json("{\n  \"source\": \"s\"\n}"))
            ),
        ]
    );
}

/// They are shown whole or not asked, as the rest is.
#[test]
fn other_fields_count_among_a_questions_lines() {
    let of = |lines: usize| {
        let preview = vec!["x"; lines].join("\n");
        json!({"questions": [{"question": "Q", "options": [{"label": "a", "preview": preview}]}]})
    };
    // The question, the label and the field's name.
    assert!(read_of(&of(MAX_LINES - 3)).is_ok());
    assert_eq!(read_of(&of(MAX_LINES - 2)), Err(Unasked::Tall));
}

#[test]
fn unasked_says_why_in_osos_words() {
    let said = [
        Unasked::Large,
        Unasked::Unread,
        Unasked::Alike,
        Unasked::Joined,
        Unasked::Questions(33),
        Unasked::Options(100),
        Unasked::Long(16 << 10),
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
            "it asks 33 questions, more than 32",
            "a question offers 100 options, more than 99",
            "one of its texts is over 16 KiB",
            "a question is over 2000 lines",
        ]
    );
}

/// The block of the questions of `input`.
fn block_of(input: &Value) -> Block {
    read(Some(input)).unwrap().1
}

/// The block is its title alone, which says how to answer: no text of Claude's (ADR 0310, as
/// amended).
#[test]
fn a_questions_block_is_one_row_that_says_how_to_answer() {
    let input = json!({"questions": [
        {
            "question": "Which part?\nOf all",
            "header": "Scope",
            "options": [{"label": "All", "description": "Every crate"}, {"label": "One"}],
        },
        {"question": "Lang?", "options": [{"label": "Rust"}]},
    ]});
    let two = block_of(&input);
    assert_eq!(two.body(), &Rendered::default());
    assert_eq!(two.questions_asked(), Some(2));
    let title = |block: &Block, place, width| block.title(place, width).text.trim_end().to_owned();
    // The key is their line's alone to say.
    assert_eq!(title(&two, (1, 1), 60), "⚠ Claude asks 2 questions");
    assert_eq!(
        title(&two, (1, 2), 60),
        format!("⚠ Claude asks 2 questions{}1 of 2", " ".repeat(29))
    );
    let one = block_of(&json!({"questions": [{"question": "Q", "options": [{"label": "a"}]}]}));
    assert_eq!(title(&one, (1, 1), 60), "⚠ Claude asks");
    assert!(one.hidden() == Hidden::Nothing);
    assert!(block(&json!({"command": "ls"})).questions_asked().is_none());
}

fn block(input: &Value) -> Block {
    crate::sessions::native::request::tests::block("Bash", input)
}

/// The call's questions are asked together: their picks start empty (ADR 0310).
#[test]
fn a_calls_questions_are_asked_together() {
    let input = input(&[("One?", &["A", "B"]), ("Two?", &["C"]), ("Three?", &["D"])]);
    let (picks, block) = read(Some(&input)).unwrap();
    let mut asking = Asking::new(picks, block);
    assert_eq!(asking.picks().asked().len(), 3);
    assert_eq!(asking.request().block.questions_asked(), Some(3));
    for (question, number) in [(0, 2), (1, 1), (2, 1)] {
        asking.picks_mut().jump(isize::try_from(question).unwrap());
        asking.picks_mut().pick(number);
        asking.picks_mut().jump(-3);
    }
    let answered = asking.picks().answered().unwrap();
    let answers: Vec<&str> = answered.iter().map(|one| one.answer.as_str()).collect();
    assert_eq!(answers, ["B", "C", "D"]);
}
