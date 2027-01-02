//! A start whose program the caller started itself, halted: the adapter attaches to it (ADR 0371).
//!
//! Must not depend on: a process.

use super::*;

fn attached() -> Talk {
    let launch = lldb().with_variable("KEY", "hush").attached(4242);
    let now = Instant::now();
    let mut talk = Talk {
        course: Course::new(launch, WAITS, now),
        now,
        sent: Vec::new(),
        news: Vec::new(),
        closed: false,
    };
    talk.hear();
    talk
}

#[test]
fn the_adapter_is_given_the_number_and_nothing_that_the_program_has_already() {
    let mut talk = attached();
    assert!(!talk.course.has_answered_start());
    talk.breakpoints("/p/a.c", &[3]);
    talk.answer(
        "initialize",
        json!({"supportsConfigurationDoneRequest": true}),
    );
    let [(_, command, said)] = &talk.sent[..] else {
        panic!("{:?}", talk.sent);
    };
    assert_eq!(command, "attach");
    assert_eq!(said["pid"], 4242);
    assert_eq!(said["program"], at("/p/prog").to_str().unwrap());
    assert_eq!(said["stopOnEntry"], false);
    assert_eq!(said["initCommands"].as_array().unwrap().len(), 3);
    for not in ["args", "cwd", "env"] {
        assert!(said.get(not).is_none(), "{not}");
    }
    // The program goes on only once its breakpoints are there.
    assert!(!talk.course.has_answered_start());
    talk.answer("attach", Value::Null);
    assert!(talk.course.has_answered_start());
    talk.event("initialized", Value::Null);
    assert_eq!(talk.waits_for(), ["setBreakpoints"]);
    talk.answer(
        "setBreakpoints",
        json!({"breakpoints": [{"verified": true, "line": 4}]}),
    );
    talk.answer("configurationDone", Value::Null);
    assert_eq!(*talk.course.state(), State::Running);
    talk.end();
    let last = talk.sent.last().unwrap();
    assert_eq!(
        (last.1.as_str(), &last.2["terminateDebuggee"]),
        ("disconnect", &true.into())
    );
}

#[test]
fn a_refused_attach_ends_the_session_and_its_initialized_starts_nothing() {
    for first in [false, true] {
        let mut talk = attached();
        talk.answer(
            "initialize",
            json!({"supportsConfigurationDoneRequest": true}),
        );
        if first {
            talk.event("initialized", Value::Null);
        }
        let seq = talk.sent("attach");
        // As Xcode's adapter says it: the words are in the error alone.
        let why = "attach failed (Not allowed to attach to process.)";
        let error = json!({"error": {"id": 3, "format": why, "showUser": true}});
        talk.say(json!({"type": "response", "request_seq": seq, "success": false, "body": error}));
        assert!(talk.course.has_answered_start());
        talk.event("initialized", Value::Null);
        assert_eq!(talk.waits_for().last(), Some(&"disconnect"));
        assert!(!talk.waits_for()[..talk.sent.len() - 1].contains(&"setBreakpoints"));
        assert_eq!(
            *talk.course.state(),
            State::Ending(Over::Failed(why.into()))
        );
    }
}

#[test]
fn an_end_before_the_answer_lets_the_number_go() {
    let mut talk = attached();
    talk.end();
    assert!(talk.course.has_answered_start() && talk.closed);
}
