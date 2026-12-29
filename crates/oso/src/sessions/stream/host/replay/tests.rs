//! What a host's replay says of what the oso before dealt with, read over a connection played
//! in this process.
//!
//! Must not depend on: a built host.

use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use oso_session_host::wire::{FromHost, Kind, Line, write_frame};
use serde_json::json;

use super::{SETTLE, read, settle};
use crate::sessions::driver::Lines;
use crate::sessions::driver::claude::wire::{self, control};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::ask::{Reply, With};
use crate::sessions::driver::request::Request;

pub(in crate::sessions::stream::host) fn ask(id: &str) -> String {
    json!({
        "type": "control_request",
        "request_id": id,
        "request": {
            "subtype": "can_use_tool",
            "tool_name": "Bash",
            "input": { "command": "make" },
            "tool_use_id": format!("t-{id}"),
        },
    })
    .to_string()
}

pub(in crate::sessions::stream::host) fn answer(id: &str) -> String {
    let allow = Reply::Allow {
        tool: "Bash".to_owned(),
        input: json!({}),
        with: With::Nothing,
    };
    wire::permission::answer(id, allow).trim_end().to_owned()
}

fn line(seq: u64, kind: Kind, bytes: &str) -> Line {
    Line {
        seq,
        kind,
        bytes: bytes.as_bytes().to_vec(),
    }
}

/// The event of the line numbered `seq` in what `lines` replay, and whether it was dealt with.
fn dealt(lines: Vec<Line>, floor: u64) -> Vec<(u64, bool)> {
    let replay = settle(Lines::Claude, lines, floor, Vec::new());
    (replay.lines.iter())
        .filter_map(|replayed| {
            let event = replayed.event.as_ref()?;
            let request = matches!(event, Event::Request(_) | Event::Cancel(_));
            request.then(|| {
                let seq = replayed.line.seq;
                (seq, replay.settled.dealt_with(event, seq))
            })
        })
        .collect()
}

/// A request before the floor, one answered, one withdrawn and one a result came after were
/// dealt with; only one still open is not. A withdrawal closes nothing again.
#[test]
fn only_a_request_still_open_is_not_dealt_with() {
    let cancel = json!({ "type": "control_cancel_request", "request_id": "withdrawn" });
    let result = json!({ "type": "result", "subtype": "success" });
    let lines = vec![
        line(1, Kind::Out, &ask("earlier")),
        line(2, Kind::In, wire::user_message("go").trim_end()),
        line(3, Kind::Out, &ask("answered")),
        line(4, Kind::In, &answer("answered")),
        line(5, Kind::Out, &ask("withdrawn")),
        line(6, Kind::Out, &cancel.to_string()),
        line(7, Kind::Out, &ask("ended")),
        line(8, Kind::Out, &result.to_string()),
        line(9, Kind::In, wire::user_message("again").trim_end()),
        line(10, Kind::Out, &ask("open")),
    ];
    let dealt = dealt(lines, 2);
    assert_eq!(
        dealt,
        [
            (1, true),
            (3, true),
            (5, true),
            (6, true),
            (7, true),
            (10, false)
        ]
    );
}

/// Each end and each message that the CLI took is known by its id before anything is handed on; its other lines are not.
#[test]
fn what_is_said_again_is_known_by_its_ids() {
    let user = |id: &str, taken: bool| {
        let message = json!({ "role": "user", "content": "go" });
        json!({ "type": "user", "uuid": id, "isReplay": taken, "message": message }).to_string()
    };
    let end = |id: &str, subtype: &str, failed: bool| {
        json!({ "type": "result", "uuid": id, "subtype": subtype, "is_error": failed }).to_string()
    };
    let lines = [
        user("taken", true),
        user("other", false),
        end("done", "success", false),
        end("failed", "error_during_execution", true),
        end("cut", "error_max_turns", true),
    ];
    let lines = (1..)
        .zip(&lines)
        .map(|(seq, text)| line(seq, Kind::Out, text));
    let replay = settle(Lines::Claude, lines.collect(), 0, Vec::new());
    assert_eq!(replay.results(), ["done", "failed", "cut"]);
    assert_eq!(replay.taken(), ["taken"]);
}

/// The ids of oso's requests among the lines it wrote say which to ask next after; the
/// person's messages are read back as the CLI would replay them.
#[test]
fn what_oso_wrote_is_read_back() {
    let lines = vec![
        line(
            1,
            Kind::In,
            control::request(0, Request::Initialize).trim_end(),
        ),
        line(
            2,
            Kind::In,
            control::request(7, Request::Interrupt).trim_end(),
        ),
        line(
            3,
            Kind::In,
            control::request(3, Request::GetUsage).trim_end(),
        ),
    ];
    assert_eq!(settle(Lines::Claude, lines, 0, Vec::new()).asked, Some(7));
    assert_eq!(settle(Lines::Claude, Vec::new(), 0, Vec::new()).asked, None);
    let message = wire::user_message("hello\nthere");
    assert_eq!(
        Lines::Claude.text(message.trim_end().as_bytes()).as_deref(),
        Some("hello\nthere")
    );
    assert_eq!(Lines::Claude.text(answer("a").as_bytes()), None);
}

/// The replay is what comes until the connection is quiet between two frames: a frame begun is
/// read whole, however slowly its rest comes; the live lines after the quiet are left unread.
#[test]
fn the_replay_ends_where_the_connection_is_quiet() {
    let (mut ours, mut host) = ControlStream::pair().unwrap();
    let frame = |seq: u64| FromHost::Line(line(seq, Kind::Out, "{}")).to_bytes();
    write_frame(&mut host, &frame(1)).unwrap();
    let mut second = Vec::new();
    write_frame(&mut second, &frame(2)).unwrap();
    let rest = second.split_off(3);
    std::io::Write::write_all(&mut host, &second).unwrap();
    let writer = std::thread::spawn(move || {
        // Past the settle, inside a frame: still read.
        std::thread::sleep(SETTLE + Duration::from_millis(100));
        std::io::Write::write_all(&mut host, &rest).unwrap();
        // Past the settle, between frames: the live lines.
        std::thread::sleep(SETTLE * 3);
        write_frame(&mut host, &frame(3)).unwrap();
        host
    });
    let began = Instant::now();
    let replay = read(Lines::Claude, &mut ours, 0, vec![1]).unwrap();
    let seqs: Vec<u64> = replay
        .lines
        .iter()
        .map(|replayed| replayed.line.seq)
        .collect();
    assert_eq!(seqs, [1, 2]);
    assert_eq!(replay.pins, [1]);
    assert!(began.elapsed() < SETTLE * 3, "{:?}", began.elapsed());
    let _host = writer.join().unwrap();
}
