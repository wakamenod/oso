//! An opencode session's stream through the host played here (ADR 0341, step 7.4).
//!
//! Must not depend on: opencode or a built host.

use std::sync::{Arc, Mutex};

use super::*;
use crate::sessions::driver::Driver;
use crate::sessions::stream::host::again::Read;

const SESSION: &str = "ses_0000000000abcdefABCDEF0001";

/// What the oso before and opencode wrote until the session was open, and its prompt.
fn started() -> Vec<(Kind, String)> {
    let info = r#"{"name":"OpenCode","version":"2.6.7"}"#;
    let text = r#"[{"type":"text","text":"hello"}]"#;
    let new = r#"{"id":2,"method":"session/new","params":{"cwd":"/w","mcpServers":[]}}"#;
    vec![
        (
            Kind::In,
            r#"{"id":1,"method":"initialize","params":{}}"#.into(),
        ),
        (
            Kind::Out,
            format!(r#"{{"id":1,"result":{{"protocolVersion":1,"agentInfo":{info}}}}}"#),
        ),
        (Kind::In, new.into()),
        (
            Kind::Out,
            format!(r#"{{"id":2,"result":{{"sessionId":"{SESSION}"}}}}"#),
        ),
        (
            Kind::In,
            format!(
                r#"{{"id":3,"method":"session/prompt","params":{{"sessionId":"{SESSION}","prompt":{text}}}}}"#
            ),
        ),
    ]
}

/// A request oso does not serve, which its reader refuses by itself.
fn unserved(id: u64) -> String {
    format!(r#"{{"id":{id},"method":"fs/read_text_file","params":{{}}}}"#)
}

/// What a host that holds `lines` gives the oso that takes it over.
fn read(lines: &[(Kind, String)]) -> (Read, ControlStream, ControlStream) {
    let (mut ours, mut host) = ControlStream::pair().unwrap();
    host.set_read_timeout(Some(PATIENCE)).unwrap();
    for (seq, (kind, bytes)) in (1..).zip(lines) {
        line(&mut host, seq, *kind, bytes);
    }
    let read = Read::of(Driver::Opencode, &mut ours, (1, Vec::new()), true).unwrap();
    (read, ours, host)
}

fn taken_over(lines: &[(Kind, String)]) -> Played {
    let (read, connection, host) = read(lines);
    let process = Arc::new(Mutex::new(stand_in()));
    let outs = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&outs);
    let connected = Connected {
        host: crate::sessions::stream::host::Host::Child(Arc::clone(&process)),
        connection,
        claude: CLAUDE,
        claude_started: std::time::UNIX_EPOCH,
    };
    let deliver = Box::new(move |out| into.lock().unwrap().push(out));
    let talk = read.talk.expect("its start was over");
    let stream = Stream::start_through(talk, connected, read.before, deliver).unwrap();
    Played {
        stream,
        host,
        process,
        outs,
    }
}

fn wrote(outs: &Mutex<Vec<Out>>) -> Vec<String> {
    (outs.lock().unwrap().iter())
        .filter_map(|out| match out {
            Out::Events(events) => Some(events),
            _ => None,
        })
        .flatten()
        .filter_map(|event| match event {
            Event::Wrote(text) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// What the log holds is handed on once, each line held is pinned before it is acked, and what
/// opencode still waits for is written, but what was answered before is not.
#[test]
fn a_replay_is_handed_on_and_held() {
    let mut lines = started();
    lines.push((Kind::Out, unserved(7)));
    lines.push((
        Kind::In,
        r#"{"id":7,"error":{"code":-32601,"message":"no"}}"#.into(),
    ));
    lines.push((Kind::Out, unserved(8)));
    let mut played = taken_over(&lines);
    let mut frames = frames_until(&mut played.host, |frame| matches!(frame, ToHost::Ack(8)));
    while !frames.iter().any(|frame| matches!(frame, ToHost::Input(_))) {
        frames.push(frame(&mut played.host));
    }
    assert_eq!(wrote(&played.outs), ["hello"]);
    let inputs: Vec<String> = (frames.iter())
        .filter(|frame| matches!(frame, ToHost::Input(_)))
        .map(input_text)
        .collect();
    assert_eq!(inputs.len(), 1, "{inputs:?}");
    assert!(inputs[0].contains(r#""id":8"#), "{inputs:?}");
    for pin in 1..=5 {
        assert!(frames.contains(&ToHost::Pin(pin)), "{frames:?}");
    }
    assert!(frames.contains(&ToHost::Floor(5)), "{frames:?}");
}

/// A turn that filled the log lost its first lines, but not what is pinned: it still runs, its answer ends
/// it, and the next prompt takes a new number.
#[test]
fn a_turn_whose_first_lines_are_gone_goes_on() {
    let mut lines = started();
    let gap = Kind::Gap {
        lines: 900,
        bytes: 40 << 20,
    };
    lines.push((gap, String::new()));
    lines.push((Kind::Out, unserved(7)));
    let mut played = taken_over(&lines);
    let frames = frames_until(&mut played.host, |frame| matches!(frame, ToHost::Input(_)));
    assert!(input_text(frames.last().unwrap()).contains(r#""id":7"#));
    assert!(played.stream.prompted());
    let refused = played.stream.word(true);
    assert!(refused.is_ok(), "{refused:?}");
    line(
        &mut played.host,
        8,
        Kind::Out,
        r#"{"id":3,"result":{"stopReason":"end_turn"}}"#,
    );
    assert!(eventually(|| !played.stream.prompted()));
    played.stream.send("next").unwrap();
    let frames = frames_until(&mut played.host, |frame| matches!(frame, ToHost::Input(_)));
    let next = input_text(frames.last().unwrap());
    assert!(
        next.contains("session/prompt") && next.contains(r#""id":4"#),
        "{next}"
    );
    let ended = |out: &Out| match out {
        Out::Events(events) => {
            (events.iter()).any(|event| matches!(event, Event::TurnEnded { .. }))
        }
        _ => false,
    };
    assert!(eventually(|| played.outs.lock().unwrap().iter().any(ended)));
}

/// A live line is read by the same reader: its own answer goes to opencode at once, and a held line
/// is pinned before its ack.
#[test]
fn a_live_line_is_answered_and_held() {
    let mut played = taken_over(&started());
    frames_until(&mut played.host, |frame| *frame == ToHost::Ack(5));
    line(&mut played.host, 6, Kind::Out, &unserved(9));
    let answered = frames_until(&mut played.host, |frame| matches!(frame, ToHost::Input(_)));
    assert!(input_text(answered.last().unwrap()).contains(r#""id":9"#));
    let options = r#"[{"optionId":"once","kind":"allow_once","name":"Allow"}]"#;
    let call = r#"{"toolCallId":"c","title":"ls","kind":"execute","status":"pending"}"#;
    let params = format!(r#"{{"sessionId":"{SESSION}","toolCall":{call},"options":{options}}}"#);
    let ask = format!(r#"{{"id":0,"method":"session/request_permission","params":{params}}}"#);
    line(&mut played.host, 7, Kind::Out, &ask);
    let frames = frames_until(&mut played.host, |frame| *frame == ToHost::Ack(7));
    assert!(frames.contains(&ToHost::Pin(7)), "{frames:?}");
}

/// opencode's end ends the stream, with its status.
#[test]
fn its_end_is_told() {
    let mut played = taken_over(&started());
    line(&mut played.host, 6, Kind::End(End::Code(3)), "");
    assert!(eventually(|| {
        let outs = played.outs.lock().unwrap();
        matches!(
            outs.last(),
            Some(Out::Ended {
                status: Some(3),
                ..
            })
        )
    }));
}

/// A start that was not over gives nothing to go on with.
#[test]
fn a_start_that_was_not_over_is_not_taken() {
    let (read, _ours, _host) = read(&started()[..3]);
    assert!(read.talk.is_none());
}
