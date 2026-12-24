//! Tests of the one door to the drivers: what it writes, it reads back.
//!
//! Must not depend on: files, threads or processes.

use serde_json::json;

use super::claude::wire;
use super::event::Event;
use super::event::ask::Reply;
use super::request::Request;
use super::{Driver, Wrote};

const CLAUDE: Driver = Driver::Claude;

/// `line` says what it is, read as the host's log gives it: without its end.
fn wrote(line: &str) -> Wrote {
    CLAUDE.wrote(line.strip_suffix('\n').unwrap().as_bytes())
}

/// What a restart's hello says it knows is what [`Driver::of`] knows (ADR 0341, step 4).
#[test]
fn the_restart_says_each_driver_this_oso_knows() {
    let names = Driver::ALL.map(Driver::name);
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
        json!("opencode"),
        json!("Claude"),
        json!(""),
        json!(3),
        json!(["claude"]),
    ] {
        assert_eq!(Driver::of(Some(&other)), None, "{other}");
    }
}
