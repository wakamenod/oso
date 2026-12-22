//! Tests of where a turn's end says when it was (ADR 0327).
//!
//! Must not depend on: threads, files or the clock.

use std::path::PathBuf;

use serde_json::json;

use super::super::turns::tests::{answer, call, read, result, said, shown, text, worked};
use super::super::{Kind, RowChange, Rows};
use crate::sessions::driver::claude::wire::peer::Peer;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::native::render::render;

/// 2026-12-19, 18:15 in a zone nine hours ahead of UTC.
const AT: i64 = 1_797_671_700;

fn at(rows: &mut Rows, now: i64) {
    rows.set_clock(Some(crate::sessions::native::status::Clock {
        now,
        offset: 9 * 3600,
    }));
}

/// The text of the last turn's end.
fn end(rows: &Rows) -> String {
    (rows.rows().iter().rev())
        .find(|row| matches!(row.kind, Kind::Result(_)))
        .map(|row| render(row, rows.directory(), 100).text)
        .unwrap()
}

/// A turn that folded says when it ended in its line, and its end's row says nothing. An answer
/// without tools says it in that row, once the next message came.
#[test]
fn one_place_says_when_a_turn_ended() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    at(&mut rows, AT);
    worked(&mut rows);
    read(&mut rows, &result(42_000));
    assert!(shown(&rows).contains("▸ Worked 42 s · 18:15 · 3 tools ("));
    assert_eq!(end(&rows), "\n");

    at(&mut rows, AT + 420);
    said(&mut rows, "And?");
    assert_eq!(end(&rows), "\n", "its line says it");
    read(&mut rows, &text("m3", "So."));
    read(&mut rows, &result(4_200));
    assert_eq!(end(&rows), "\n", "the row above the composer says it");
    assert_eq!(rows.newest_end().unwrap().result.millis, Some(4_200));
    let ended = rows.rows().len() - 1;
    rows.note("a note");
    let background = json!({"type": "system", "subtype": "other"});
    assert!(
        read(&mut rows, &background).is_empty(),
        "a note is no message"
    );

    let _ = rows.sent("Next");
    let replay = json!({"type": "user", "isReplay": true, "message": {"content": "Next"}});
    let changes = read(&mut rows, &replay);
    assert_eq!(changes.first(), Some(&RowChange::Changed(ended)));
    assert_eq!(end(&rows), "  4.2 s · 18:22\n\n");
    assert!(rows.newest_end().is_none());
}

/// A turn another session's message split, of which two parts folded, has no line that says its
/// time: its end's row does. A command the CLI ran itself says none.
#[test]
fn a_split_turn_says_when_it_ended_in_its_row() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    at(&mut rows, AT);
    said(&mut rows, "Go");
    read(&mut rows, &call("a", "Bash"));
    read(&mut rows, &answer("a"));
    let peer = Peer {
        from: Some("b".to_owned()),
        body: "Hi".to_owned(),
    };
    rows.peer(peer);
    read(&mut rows, &call("b", "Read"));
    read(&mut rows, &answer("b"));
    read(&mut rows, &result(42_000));
    said(&mut rows, "Next");
    assert_eq!(end(&rows), "  42 s · 18:15\n\n");
    assert_eq!(shown(&rows).matches("18:15").count(), 1);

    let mut command = result(3);
    command["local_command"] = json!("model");
    read(&mut rows, &command);
    said(&mut rows, "More");
    assert_eq!(end(&rows), "\n");
}

/// An earlier turn says when its newest line was written, with its day where that changes.
#[test]
fn earlier_turns_say_when_they_ended() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    at(&mut rows, AT + 86_400);
    let (mut said, mut times) = (Vec::new(), Vec::new());
    for (id, ended) in [("a", AT), ("b", AT + 420), ("c", AT + 86_400)] {
        let mut line = call(id, "Bash");
        line["message"]["role"] = json!("assistant");
        let call = crate::sessions::driver::claude::wire::transcript::said(
            line.to_string().as_bytes(),
            crate::sessions::driver::claude::wire::transcript::Shows::Message,
        );
        let ended = u64::try_from(ended).unwrap() * 1000;
        said.push(Said::Prompt {
            images: Default::default(),
            text: "Go".into(),
            uuid: None,
        });
        times.push(Some(ended - 42_000));
        said.push(call.unwrap().unwrap());
        times.push(Some(ended));
    }
    rows.past_at(said, &times, true);
    let text = shown(&rows);
    let lines: Vec<&str> = (text.lines().filter(|line| line.starts_with('▸')))
        .filter(|line| line.contains("Worked"))
        .collect();
    assert_eq!(
        lines,
        [
            "▸ Worked 42 s · 12-19 18:15 · 1 tool (Bash 1)",
            "▸ Worked 42 s · 18:22 · 1 tool (Bash 1)",
            "▸ Worked 42 s · 12-20 18:15 · 1 tool (Bash 1)",
        ]
    );
}
