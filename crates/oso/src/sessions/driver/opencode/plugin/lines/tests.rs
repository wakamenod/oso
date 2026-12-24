//! The plugin's lines, as text: what is read, what is refused, and what is written.
//!
//! Must not depend on: sockets, threads or the UI.

use super::{Hello, How, Line, MAX_RUNNING, Refused, hello, interrupt, line};

#[test]
fn a_first_line_says_whether_the_hook_stands_and_what_runs() {
    let read = |running: &[&str]| {
        Ok(Hello {
            hook: true,
            running: running.iter().map(|&id| id.to_owned()).collect(),
        })
    };
    assert_eq!(hello(r#"{"oso":1,"hook":true,"running":[]}"#), read(&[]));
    assert_eq!(
        hello(r#"{"oso":1,"hook":true,"running":["ses_a1","ses_B2"],"more":1}"#),
        read(&["ses_a1", "ses_B2"])
    );
    let off = hello(r#"{"oso":1,"hook":false,"running":[]}"#);
    assert_eq!(off.map(|hello| hello.hook), Ok(false));
}

#[test]
fn a_first_line_that_does_not_fit_is_refused_and_says_why() {
    for text in [
        r#"{"oso":2,"hook":true,"running":[]}"#,
        r#"{"oso":"1","hook":true,"running":[]}"#,
        r#"{"hook":true,"running":[]}"#,
    ] {
        assert_eq!(hello(text), Err(Refused::Version), "{text}");
    }
    let many = vec!["\"ses_a\""; MAX_RUNNING + 1].join(",");
    let many = format!(r#"{{"oso":1,"hook":true,"running":[{many}]}}"#);
    for text in [
        "",
        "1",
        "[]",
        "{",
        r#"{"oso":1,"running":[]}"#,
        r#"{"oso":1,"hook":"true","running":[]}"#,
        r#"{"oso":1,"hook":true}"#,
        r#"{"oso":1,"hook":true,"running":{}}"#,
        r#"{"oso":1,"hook":true,"running":[1]}"#,
        r#"{"oso":1,"hook":true,"running":["ses_a","../x"]}"#,
        &many,
    ] {
        assert_eq!(hello(text), Err(Refused::Unread), "{text}");
    }
}

#[test]
fn a_turns_lines_say_whose_it_is_and_how_it_ended() {
    let read = |kind: &str| line(&format!(r#"{{"type":"{kind}","session":"ses_a"}}"#));
    let ended = |how| Some(Line::Ended("ses_a".to_owned(), how));
    assert_eq!(
        read("session.execution.started"),
        Some(Line::Started("ses_a".to_owned()))
    );
    assert_eq!(read("session.execution.succeeded"), ended(How::Succeeded));
    assert_eq!(read("session.execution.failed"), ended(How::Failed));
    assert_eq!(
        read("session.execution.interrupted"),
        ended(How::Interrupted)
    );
    assert_eq!(read("idle"), ended(How::Unsaid));
}

#[test]
fn a_later_kind_is_passed_over_and_what_is_no_line_is_not() {
    for text in [
        r#"{"type":"session.execution.paused","session":"ses_a"}"#,
        r#"{"type":"started","session":"ses_a"}"#,
        r#"{"type":"idle"}"#,
        r#"{"type":"idle","session":"other"}"#,
        r#"{"type":"idle","session":"ses_a b"}"#,
    ] {
        assert_eq!(line(text), Some(Line::Other), "{text}");
    }
    for text in ["", "1", "{", "{}", r#"{"type":1}"#, r#"{"oso":1}"#] {
        assert_eq!(line(text), None, "{text}");
    }
}

#[test]
fn only_an_id_of_opencodes_is_written() {
    assert_eq!(
        interrupt("ses_a1").as_deref(),
        Some("{\"interrupt\":\"ses_a1\"}\n")
    );
    for id in ["", "ses_", "ses_a\n{}", "other"] {
        assert_eq!(interrupt(id), None, "{id:?}");
    }
}
