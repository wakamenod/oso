//! A side question's lines (ADR 0239), against the CLI's recorded ones (2.1.337, signed in and
//! signed out) and shapes made to reach each branch.
//!
//! Must not depend on: the app or a process.

use serde_json::{Value, json};

use super::{Fallback, MAX_ANSWER, MAX_NOTICE, Past, Progress, SideAnswer, request};
use crate::sessions::driver::claude::wire::control::{Answer, cancel};
use crate::sessions::driver::claude::wire::{Own, TOO_LONG, parse};
use crate::sessions::driver::event::Event;

const RECORDED: &str = include_str!("../../../../native/fixtures/2.1.337/side_question.jsonl");
const WRITTEN: &str = include_str!("../../../../native/fixtures/2.1.337/side_question.input.jsonl");
const SIGNED_OUT: &str =
    include_str!("../../../../native/fixtures/2.1.337/side_question_signed_out.jsonl");

fn events(lines: &str) -> Vec<Event> {
    lines.lines().map(|line| parse(line.as_bytes())).collect()
}

fn answer_to(events: &[Event], id: u64) -> &Answer {
    (events.iter())
        .find_map(|event| match event {
            Event::Claude(Own::Answer(answer)) if answer.id == Some(id) => Some(answer),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no answer to oso-{id}"))
}

fn said(answer: &Answer) -> &SideAnswer {
    answer.side.as_deref().expect("a side question's answer")
}

#[test]
fn the_recorded_answers_progress_and_cancel_are_read() {
    let events = events(RECORDED);
    let started: Vec<u64> = (events.iter())
        .filter_map(|event| match event {
            Event::Claude(Own::Progress {
                id,
                progress: Progress::Started,
            }) => Some(*id),
            _ => None,
        })
        .collect();
    assert_eq!(started, [1, 2, 3, 4, 5, 6]);

    let answered = |id| said(answer_to(&events, id)).clone();
    let plain = |text: &str| SideAnswer {
        text: Some(text.to_owned()),
        ..SideAnswer::default()
    };
    assert_eq!(answered(1), plain("4271"), "from an earlier turn");
    assert_eq!(answered(2), plain("4272"), "a follow-up through history");
    assert_eq!(answered(3), plain("4271"), "asked during a turn");
    // Answered after the turn it was asked in was interrupted.
    let story = answered(5);
    assert!(!story.synthetic && story.text.as_deref().is_some_and(|t| t.len() > 200));
    // A question that needs a file: the model says so, in its own words.
    let file = answered(6);
    assert!(
        !file.synthetic
            && file
                .text
                .as_deref()
                .is_some_and(|t| t.contains("notes.txt"))
    );

    let cancelled = answer_to(&events, 4);
    assert_eq!(cancelled.error.as_deref(), Some("Side question cancelled"));
    assert_eq!(cancelled.side, None);
    // The interrupt's answer is no side question's.
    assert_eq!(answer_to(&events, 7).side, None);
}

#[test]
fn signed_out_the_api_error_is_a_synthetic_success() {
    let events = events(SIGNED_OUT);
    assert_eq!(
        events[0],
        Event::Claude(Own::Progress {
            id: 1,
            progress: Progress::Started
        })
    );
    let answer = answer_to(&events, 1);
    assert_eq!(answer.error, None);
    assert_eq!(
        said(answer),
        &SideAnswer {
            text: Some("(API error: Not logged in · Please run /login)".to_owned()),
            synthetic: true,
            ..SideAnswer::default()
        }
    );
}

#[test]
fn the_request_is_written_as_it_was_recorded() {
    let written: Vec<Value> = (WRITTEN.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let first = "What number did I ask you to remember? Answer with the number only.";
    let line = request(1, first, &[]);
    assert!(line.ends_with('\n') && !line.trim_end().contains('\n'));
    let value: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(value, written[2], "no history: no field");
    let past = Past {
        question: first,
        response: "4271",
        notice: None,
    };
    let line = request(2, "Add 1 to it. Answer with the number only.", &[past]);
    assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), written[3]);
    let line = cancel(4);
    assert_eq!(serde_json::from_str::<Value>(&line).unwrap(), written[7]);
    assert!(line.ends_with('\n'));

    let noticed = Past {
        notice: Some("answered by another model"),
        ..past
    };
    let value: Value = serde_json::from_str(&request(9, "q", &[past, noticed])).unwrap();
    assert_eq!(
        value["request"]["history"],
        json!([
            {"question": first, "response": "4271"},
            {"question": first, "response": "4271", "fallback_notice": "answered by another model"},
        ])
    );
    // A question is written as given, whatever it holds.
    let odd = "\"}\n{\"type\":\"user\"";
    let line = request(3, odd, &[]);
    assert_eq!(line.matches('\n').count(), 1);
    let value: Value = serde_json::from_str(&line).unwrap();
    assert_eq!(value["request"]["question"], odd);
}

fn answer_of(body: Value) -> Option<SideAnswer> {
    let line = json!({
        "type": "control_response",
        "response": {"subtype": "success", "request_id": "oso-3", "response": body},
    });
    match parse(line.to_string().as_bytes()) {
        Event::Claude(Own::Answer(answer)) => answer.side.map(|side| *side),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_answer_is_cut_and_its_fallback_read() {
    let long = "é".repeat(MAX_ANSWER);
    let cut = answer_of(json!({"response": long, "synthetic": false})).unwrap();
    assert!(cut.cut && cut.text.as_ref().unwrap().len() <= MAX_ANSWER);

    let fallback = answer_of(json!({
        "response": "an answer",
        "synthetic": false,
        "refusal_fallback": {
            "original_model": "claude-opus-5-5",
            "fallback_model": "x".repeat(1000),
            "content": "n".repeat(10_000),
        },
    }))
    .unwrap();
    let Some(Fallback {
        original_model,
        fallback_model,
        notice,
    }) = fallback.fallback
    else {
        panic!("a fallback");
    };
    assert_eq!(original_model, "claude-opus-5-5");
    assert_eq!(fallback_model, TOO_LONG);
    assert_eq!(notice.len(), MAX_NOTICE);

    // A null response is a side question's, with no text.
    assert_eq!(
        answer_of(json!({"response": null, "synthetic": false})),
        Some(SideAnswer::default())
    );
    assert_eq!(
        answer_of(json!({"response": null})),
        Some(SideAnswer::default())
    );
    // Another request's answer is none.
    assert_eq!(answer_of(json!({"still_queued": []})), None);
    assert_eq!(answer_of(json!({"response": {"session": {}}})), None);
    // Odd types are no text.
    assert_eq!(
        answer_of(json!({"response": 1, "synthetic": "yes"})),
        None,
        "neither field has its type"
    );
    assert_eq!(
        answer_of(json!({"response": 1, "synthetic": true})),
        Some(SideAnswer {
            synthetic: true,
            ..SideAnswer::default()
        })
    );
}

#[test]
fn progress_is_read_for_oso_s_requests_only() {
    let progress = |line: Value| parse(line.to_string().as_bytes());
    assert_eq!(
        progress(json!({
            "type": "system", "subtype": "control_request_progress", "request_id": "oso-2",
            "status": "api_retry", "attempt": 2, "max_retries": 10, "retry_delay_ms": 500,
            "error_status": 529,
        })),
        Event::Claude(Own::Progress {
            id: 2,
            progress: Progress::Retry {
                attempt: Some(2),
                max: Some(10)
            }
        })
    );
    assert_eq!(
        progress(json!({
            "type": "system", "subtype": "control_request_progress", "request_id": "oso-2",
            "status": "api_retry", "attempt": "two",
        })),
        Event::Claude(Own::Progress {
            id: 2,
            progress: Progress::Retry {
                attempt: None,
                max: None
            }
        })
    );
    assert_eq!(
        progress(json!({
            "type": "system", "subtype": "control_request_progress", "request_id": "oso-2",
            "status": "done",
        })),
        Event::Claude(Own::Progress {
            id: 2,
            progress: Progress::Other
        })
    );
    for id in [json!("req_1"), json!("oso-x"), json!(2), Value::Null] {
        assert_eq!(
            progress(json!({
                "type": "system", "subtype": "control_request_progress", "request_id": id,
                "status": "started",
            })),
            Event::Other("system/control_request_progress".to_owned())
        );
    }
}
