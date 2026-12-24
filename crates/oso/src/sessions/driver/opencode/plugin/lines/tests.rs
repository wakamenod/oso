//! The plugin's lines, as text: what is read, what is refused, and what is written.
//!
//! Must not depend on: sockets, threads or the UI.

use super::{Hello, How, Line, MAX_DIRECTORY, MAX_RUNNING, Refused, hello, interrupt, line};

#[test]
fn a_first_line_says_whether_the_hook_stands_and_what_runs() {
    let read = |running: &[&str]| {
        Ok(Hello {
            hook: true,
            directory: "/d".to_owned(),
            running: running.iter().map(|&id| id.to_owned()).collect(),
        })
    };
    assert_eq!(
        hello(r#"{"oso":1,"hook":true,"directory":"/d","running":[]}"#),
        read(&[])
    );
    assert_eq!(
        hello(r#"{"oso":1,"hook":true,"directory":"/d","running":["ses_a1","ses_B2"],"more":1}"#),
        read(&["ses_a1", "ses_B2"])
    );
    let off = hello(r#"{"oso":1,"hook":false,"directory":"/d","running":[]}"#);
    assert_eq!(off.map(|hello| hello.hook), Ok(false));
}

#[test]
fn a_first_line_that_does_not_fit_is_refused_and_says_why() {
    for text in [
        r#"{"oso":2,"hook":true,"directory":"/d","running":[]}"#,
        r#"{"oso":"1","hook":true,"directory":"/d","running":[]}"#,
        r#"{"hook":true,"directory":"/d","running":[]}"#,
    ] {
        assert_eq!(hello(text), Err(Refused::Version), "{text}");
    }
    let many = vec!["\"ses_a\""; MAX_RUNNING + 1].join(",");
    let many = format!(r#"{{"oso":1,"hook":true,"directory":"/d","running":[{many}]}}"#);
    for text in [
        "",
        "1",
        "[]",
        "{",
        r#"{"oso":1,"running":[]}"#,
        r#"{"oso":1,"hook":"true","directory":"/d","running":[]}"#,
        r#"{"oso":1,"hook":true,"directory":"/d"}"#,
        r#"{"oso":1,"hook":true,"directory":"/d","running":{}}"#,
        r#"{"oso":1,"hook":true,"directory":"/d","running":[1]}"#,
        r#"{"oso":1,"hook":true,"directory":"/d","running":["ses_a","../x"]}"#,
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

#[test]
fn a_directory_is_absolute_short_and_plain() {
    let first = |directory: &str| {
        let directory = serde_json::Value::from(directory);
        hello(&format!(
            r#"{{"oso":1,"hook":true,"directory":{directory},"running":[]}}"#
        ))
        .map(|hello| hello.directory)
    };
    let longest = format!("/{}", "a".repeat(MAX_DIRECTORY - 1));
    for good in ["/", "/a b/\u{3042}", &longest] {
        assert_eq!(first(good).as_deref(), Ok(good));
    }
    let long = format!("{longest}a");
    for bad in ["", "a", "./a", "/a\nb", "/\u{1b}[31m", "/\u{85}", &long] {
        assert_eq!(first(bad), Err(Refused::Unread), "{bad:?}");
    }
    let none = r#"{"oso":1,"hook":true,"running":[]}"#;
    assert_eq!(hello(none), Err(Refused::Unread));
}

#[test]
fn a_move_and_a_request_that_waits_are_read() {
    let session = || "ses_a".to_owned();
    assert_eq!(
        line(r#"{"type":"moved","session":"ses_a","directory":"/b"}"#),
        Some(Line::Moved(session(), "/b".to_owned()))
    );
    assert_eq!(
        line(r#"{"type":"asked","session":"ses_a","why":"x"}"#),
        Some(Line::Asked(session()))
    );
    for text in [
        r#"{"type":"moved","session":"ses_a"}"#,
        r#"{"type":"moved","session":"ses_a","directory":"b"}"#,
        r#"{"type":"asked"}"#,
    ] {
        assert_eq!(line(text), Some(Line::Other), "{text}");
    }
}
