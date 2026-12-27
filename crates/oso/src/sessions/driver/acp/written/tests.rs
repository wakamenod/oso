//! That what oso writes reads back as what it was.
//!
//! Must not depend on: `app`, threads or a process.

use super::super::connection::Sent;
use super::super::handshake::{self, Open};
use super::super::{Id, Why, options, prompt, refuse};
use super::{Opening, Written, written};
use crate::sessions::driver::opencode::lines;

fn read(line: &str) -> Written {
    assert!(line.ends_with('\n'));
    written(line.trim_end().as_bytes())
}

#[test]
fn each_request_says_what_it_asked() {
    let request = |number, what, text: Option<&str>| Written::Request {
        number,
        what,
        text: text.map(str::to_owned),
    };
    let open = |number, loads, session: Option<&str>| {
        Written::Open(Opening {
            number,
            loads,
            session: session.map(str::to_owned),
            directory: "/w".to_owned(),
        })
    };
    for (line, wrote) in [
        (
            handshake::initialize(1, "1", None),
            request(1, Sent::Initialize, None),
        ),
        (handshake::open(2, Open::New, "/w"), open(2, false, None)),
        (
            handshake::open(3, Open::Resume("s"), "/w"),
            open(3, false, Some("s")),
        ),
        (
            handshake::open(4, Open::Load("s"), "/w"),
            open(4, true, Some("s")),
        ),
        (
            prompt::prompt(5, "s", "two\nlines \"x\""),
            request(5, Sent::Prompt, Some("two\nlines \"x\"")),
        ),
        (prompt::empty(6, "s"), request(6, Sent::Prompt, None)),
        (
            lines::steer(6, "s", "wait"),
            request(6, Sent::Other, Some("wait")),
        ),
        (
            options::set(6, "s", "model", "m"),
            request(6, Sent::Set, None),
        ),
        (prompt::cancel("s"), Written::Cancel("s".to_owned())),
        (
            refuse(&Id::Text("q".to_owned()), "x", Why::Method),
            Written::Answer {
                id: Id::Text("q".to_owned()),
                option: None,
            },
        ),
    ] {
        assert_eq!(read(&line), wrote, "{line}");
    }
}

#[test]
fn any_other_line_is_nothing() {
    for line in [
        "",
        "x",
        "[]",
        "{}",
        r#"{"id":null,"result":{}}"#,
        r#"{"id":-1,"method":"m"}"#,
    ] {
        assert_eq!(written(line.as_bytes()), Written::Other, "{line}");
    }
}
