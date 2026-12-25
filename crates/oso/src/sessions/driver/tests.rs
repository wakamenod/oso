//! Tests of the one door to the drivers: what it writes, it reads back.
//!
//! Must not depend on: files, threads or processes.

use serde_json::json;

use super::claude::wire;
use super::event::Event;
use super::event::ask::Reply;
use super::request::Request;
use super::{Driver, Lines, Wrote};

const CLAUDE: Lines = Lines::Claude;

/// `line` says what it is, read as the host's log gives it: without its end.
fn wrote(line: &str) -> Wrote {
    CLAUDE.wrote(line.strip_suffix('\n').unwrap().as_bytes())
}

/// What a restart's hello says it takes over is what a state can be read for (ADR 0341, step 4).
#[test]
fn the_restart_says_each_driver_whose_running_sessions_it_takes_over() {
    let names: Vec<&str> = (Driver::ALL.into_iter())
        .filter(|driver| driver.lines().is_some())
        .map(Driver::name)
        .collect();
    assert_eq!(names, crate::carry::natives::NATIVE_DRIVERS);
}

#[test]
fn each_line_it_writes_it_knows_again() {
    assert_eq!(wrote(&CLAUDE.message("go")), Wrote::Message);
    assert_eq!(wrote(&CLAUDE.first()), Wrote::Request(0));
    let interrupt = CLAUDE.request(7, Request::Interrupt);
    assert_eq!(wrote(&interrupt), Wrote::Request(7));
    for reply in [Reply::Deny("no".into()), Reply::Refuse("none".into())] {
        assert_eq!(wrote(&CLAUDE.answer("a", reply)), Wrote::Answer("a".into()));
    }
    for other in [
        "",
        "[]",
        "{",
        r#"{"type":"control_response"}"#,
        r#"{"type":"control_request","request_id":"x-1"}"#,
    ] {
        assert_eq!(CLAUDE.wrote(other.as_bytes()), Wrote::Other, "{other}");
    }
}

#[test]
fn the_text_of_a_message_is_read_back_and_of_nothing_else() {
    let message = CLAUDE.message("hello\nthere");
    assert_eq!(
        CLAUDE.text(message.as_bytes()).as_deref(),
        Some("hello\nthere")
    );
    assert_eq!(CLAUDE.text(CLAUDE.first().as_bytes()), None);
}

#[test]
fn only_the_answer_to_the_first_line_answers_it() {
    let answer = |id: &str| {
        let response = json!({ "subtype": "success", "request_id": id, "response": {} });
        let line = json!({ "type": "control_response", "response": response });
        CLAUDE.parse(line.to_string().as_bytes())
    };
    assert!(CLAUDE.answers_first(&answer("oso-0")));
    assert!(!CLAUDE.answers_first(&answer("oso-1")));
    assert!(!CLAUDE.answers_first(&Event::RequestUnread));
}

#[test]
fn it_reads_what_the_drivers_own_reader_reads() {
    let line = br#"{"type":"system","subtype":"bridge_state","state":"ready"}"#;
    assert_eq!(CLAUDE.parse(line), wire::parse(line));
}

/// Each driver is read by the name it is written with, and no other value names one.
#[test]
fn a_driver_is_known_by_its_name_alone_and_none_named_is_claudes() {
    for driver in Driver::ALL {
        assert_eq!(Driver::of(Some(&json!(driver.name()))), Some(driver));
    }
    assert_eq!(Driver::of(None), Some(Driver::Claude));
    assert_eq!(Driver::of(Some(&json!(null))), Some(Driver::Claude));
    for other in [
        json!("unknown"),
        json!("Claude"),
        json!(""),
        json!(3),
        json!(["claude"]),
    ] {
        assert_eq!(Driver::of(Some(&other)), None, "{other}");
    }
}

/// No line of opencode's is read back where only a line is given: a host's log, a state.
#[test]
fn only_claude_is_read_by_its_lines_alone() {
    let read: Vec<Driver> = (Driver::ALL.into_iter())
        .filter(|driver| driver.lines().is_some())
        .collect();
    assert_eq!(read, [Driver::Claude]);
}

/// As measured with opencode 2.6.7: it trims a message as JavaScript does, and then runs one that
/// starts with `/` and a command's name. Any other character before the `/` keeps it text.
#[test]
fn a_text_opencode_would_run_is_known_however_it_is_spaced() {
    let reads = |text: &str| Driver::Opencode.reads_command(text);
    let spaced = [
        " ",
        "\t",
        "\n",
        "\r\n",
        "\u{a0}",
        "\u{3000}",
        "\u{feff}",
        " \n\u{a0}",
    ];
    for before in spaced.into_iter().chain([""]) {
        assert!(reads(&format!("{before}/init is not it")), "{before:?}");
    }
    for text in [
        "",
        " ",
        "/",
        "/ init",
        "No: /init",
        "- /init",
        "`/init`",
        "\\/init",
        "!ls",
        "#x",
    ] {
        assert!(!reads(text), "{text:?}");
    }
    for text in ["\u{200b}/init", "see\n/init"] {
        assert!(!reads(text), "{text:?}");
    }
}

/// Claude Code's escape is a space, which opencode takes off again: what goes to opencode is refused.
#[test]
fn composed_text_that_opencode_would_run_is_refused() {
    for text in ["/init", " /init now", "\u{a0}/init"] {
        let escaped = crate::sessions::send::for_claude(text, None);
        assert!(Driver::Opencode.reads_command(&escaped), "{text:?}");
        assert!(
            Driver::Opencode.refuses_composed(text).is_some(),
            "{text:?}"
        );
        assert_eq!(Driver::Claude.refuses_composed(text), None);
    }
    assert!(Driver::Claude.reads_command("!ls"));
    assert_eq!(Driver::Opencode.refuses_composed("!ls"), None);
    assert_eq!(Driver::Opencode.refuses_composed("a.rs:3 /init"), None);
}
