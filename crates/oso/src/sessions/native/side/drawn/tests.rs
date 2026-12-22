//! `*btw: NAME*`'s text (ADR 0239): each exchange's question, answer or note, and the question
//! being answered with its wait.
//!
//! Must not depend on: the app or a process; the tests give the instants.

use std::time::{Duration, Instant};

use oso_core::syntax::Highlight;

use super::{Drawn, draw};
use crate::sessions::driver::claude::wire::side::{Fallback, Progress, SideAnswer};
use crate::sessions::native::control::tests::on;
use crate::sessions::native::side::{Line, Side};

fn id(line: Line) -> u64 {
    let value: serde_json::Value = serde_json::from_str(&line.into_text()).unwrap();
    let id = value["request_id"].as_str().unwrap();
    id.strip_prefix("oso-").unwrap().parse().unwrap()
}

/// The text of each look of `drawn` in `look`, but a reply's indent.
fn in_look(drawn: &Drawn, look: Highlight) -> Vec<&str> {
    (drawn.looks.iter())
        .filter(|(_, l)| *l == look)
        .map(|(range, _)| &drawn.text[range.clone()])
        .filter(|text| !text.trim().is_empty())
        .collect()
}

#[test]
fn nothing_asked_says_how_to_ask() {
    let drawn = draw(&Side::default(), Instant::now(), 80);
    assert_eq!(drawn.text, "No side questions yet: a asks one.\n");
}

#[test]
fn each_exchange_shows_its_question_and_its_answer_or_note_and_the_one_in_flight_its_wait() {
    let now = Instant::now();
    let mut control = on(now);
    let mut side = Side::default();
    let answered = |side: &mut Side, control: &mut _, question, answer: SideAnswer| {
        let asked = id(side.ask(Some(control), question, now).unwrap());
        assert!(side.answered(asked, None, Some(&answer)));
    };
    let said = |text: &str| SideAnswer {
        text: Some(text.to_owned()),
        ..SideAnswer::default()
    };
    answered(
        &mut side,
        &mut control,
        "why?",
        said("Because **it** is.\n\n- one"),
    );
    let fallback = Fallback {
        original_model: "opus".to_owned(),
        fallback_model: "sonnet".to_owned(),
        notice: "n".to_owned(),
    };
    let answer = SideAnswer {
        fallback: Some(fallback),
        ..said("So.")
    };
    answered(&mut side, &mut control, "and?", answer);
    let synthetic = SideAnswer {
        synthetic: true,
        ..said("(API error: Not logged in)")
    };
    answered(&mut side, &mut control, "who?", synthetic);
    let asked = id(side.ask(Some(&mut control), "late?", now).unwrap());
    side.answered(asked, Some("Session is shutting down"), None);
    let _ = side.ask(Some(&mut control), "gone?", now).unwrap();
    side.cancel(Some(&mut control));
    let asked = id(side.ask(Some(&mut control), "now?", now).unwrap());

    let later = now + Duration::from_secs(4);
    let drawn = draw(&side, later, 80);
    assert_eq!(
        drawn.text,
        "/btw why?\n  Because it is.\n\n  • one\n\
         \n/btw and?\n  Answered by sonnet in place of opus\n  So.\n\
         \n/btw who?\n  (API error: Not logged in)\n\
         \n/btw late?\n  Failed: Session is shutting down\n\
         \n/btw gone?\n  Cancelled.\n\
         \n/btw now?\n  waiting · 4 s\n"
    );
    assert_eq!(in_look(&drawn, Highlight::SessionHeading), ["/btw "; 6]);
    assert_eq!(
        in_look(&drawn, Highlight::SessionQuiet),
        [
            "Answered by sonnet in place of opus",
            "(API error: Not logged in)",
            "Cancelled."
        ]
    );
    assert_eq!(
        in_look(&drawn, Highlight::SessionFailed),
        ["Failed: Session is shutting down"]
    );
    assert_eq!(
        in_look(&drawn, Highlight::SessionWorking),
        ["waiting · 4 s"]
    );
    // The reply's own looks, as the transcript has them, are where its text is.
    let bold = drawn.text.find("it is").unwrap();
    assert!(
        drawn.looks.iter().any(|(range, _)| range.start == bold),
        "{:?}",
        drawn.looks
    );

    side.progress(
        asked,
        Progress::Retry {
            attempt: Some(2),
            max: Some(10),
        },
    );
    let drawn = draw(&side, later, 80);
    assert!(drawn.text.ends_with("/btw now?\n  Retrying (2/10) · 4 s\n"));
}
