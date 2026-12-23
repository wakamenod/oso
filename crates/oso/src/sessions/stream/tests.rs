//! A native session's stream read in lines and handed on in batches (ADR 0165).
//!
//! Must not depend on: a process; these tests read from bytes in memory.

use std::io::Read;
use std::sync::Mutex;
use std::sync::mpsc;

use serde_json::{Value, json};

use super::batch::batch;
use super::pause::Pausing;
use super::read::{Item, Next, Pending};
use super::write::{Line, Queue, offer};
use super::{MAX_ANSWERS, MAX_WAITING, NotSent, Out};
use crate::sessions::driver::Driver;
use crate::sessions::driver::claude::wire;
use crate::sessions::driver::event::ask::{Reply, Request, With};
use crate::sessions::driver::event::{Event, MAX_LINE};
use crate::sessions::native::asks::Made;

#[cfg(unix)]
mod pause;

/// Bytes read at most `capacity` at a time.
struct Trickle<'a>(&'a [u8], usize);

impl Read for Trickle<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let n = self.1.min(into.len()).min(self.0.len());
        into[..n].copy_from_slice(&self.0[..n]);
        self.0 = &self.0[n..];
        Ok(n)
    }
}

/// The lines read from `bytes`, read `capacity` at a time: each a line, or the length of one
/// skipped.
fn lines(bytes: &[u8], capacity: usize) -> Vec<Result<Vec<u8>, usize>> {
    let mut pending = Pending::default();
    let mut from = Trickle(bytes, capacity);
    let mut read = Vec::new();
    let mut push = |next| match next {
        Next::Line(line) => read.push(Ok(line)),
        Next::Long(length) => read.push(Err(length)),
        Next::More => unreachable!(),
    };
    loop {
        match pending.next() {
            Next::More => {
                if pending.fill(&mut from).unwrap() == 0 {
                    pending.last().into_iter().for_each(&mut push);
                    return read;
                }
            }
            next => push(next),
        }
    }
}

/// A writer's pause state, for a writer no pause reaches: it wakes no reader, so it needs no
/// wake pair, which exists only on Unix.
fn pausing() -> Pausing {
    Pausing::new(Vec::new())
}

/// Writes `lines` on `written`, as the writer does.
fn write(written: Written, lines: &super::write::Lines) {
    super::write::write(Driver::Claude, written, lines, &pausing(), |_| None);
}

#[test]
fn lines_are_read_whole_across_reads() {
    for capacity in [1, 3, 64] {
        assert_eq!(
            lines(b"{\"a\":1}\n\n{\"b\"", capacity),
            vec![
                Ok(b"{\"a\":1}".to_vec()),
                Ok(Vec::new()),
                Ok(b"{\"b\"".to_vec())
            ]
        );
    }
}

#[test]
fn a_line_past_the_limit_is_skipped_and_reading_goes_on() {
    let mut bytes = vec![b'x'; MAX_LINE + 1];
    bytes.extend_from_slice(b"\nok\n");
    assert_eq!(
        lines(&bytes, 64 << 10),
        vec![Err(MAX_LINE + 1), Ok(b"ok".to_vec())]
    );
}

#[test]
fn events_go_on_in_batches_then_the_end() {
    let (queue, events) = mpsc::sync_channel(16);
    for _ in 0..3 {
        queue.send(Item::Event(Event::Other("x".into()))).unwrap();
    }
    queue
        .send(Item::Ended {
            status: Some(0),
            stderr: "bye".into(),
        })
        .unwrap();
    let got = std::sync::Arc::new(Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&got);
    batch(
        &events,
        Box::new(move |out| into.lock().unwrap().push(out)),
        None,
    );
    let got = std::mem::take(&mut *got.lock().unwrap());
    let events: usize = got
        .iter()
        .map(|out| match out {
            Out::Events(events) => events.len(),
            Out::Ended { .. } | Out::Past(_) | Out::Asked(_) | Out::Paused { .. } => 0,
        })
        .sum();
    assert_eq!(events, 3);
    assert!(matches!(
        got.last(),
        Some(Out::Ended { status: Some(0), stderr }) if stderr == "bye"
    ));
}

#[test]
fn a_reader_gone_without_an_end_ends_the_session() {
    let (queue, events) = mpsc::sync_channel(16);
    queue.send(Item::Event(Event::Other("x".into()))).unwrap();
    drop(queue);
    let got = std::sync::Arc::new(Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&got);
    batch(
        &events,
        Box::new(move |out| into.lock().unwrap().push(out)),
        None,
    );
    let got = std::mem::take(&mut *got.lock().unwrap());
    assert!(matches!(got.first(), Some(Out::Events(events)) if events.len() == 1));
    assert!(matches!(got.last(), Some(Out::Ended { status: None, .. })));
}

#[test]
fn a_batch_holds_at_most_its_most() {
    let (queue, events) = mpsc::sync_channel(super::MAX_BATCH * 3);
    for _ in 0..super::MAX_BATCH * 2 + 1 {
        queue.send(Item::Event(Event::Other("x".into()))).unwrap();
    }
    queue
        .send(Item::Ended {
            status: Some(0),
            stderr: String::new(),
        })
        .unwrap();
    let got = std::sync::Arc::new(Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&got);
    batch(
        &events,
        Box::new(move |out| into.lock().unwrap().push(out)),
        None,
    );
    let got = std::mem::take(&mut *got.lock().unwrap());
    let sizes: Vec<usize> = got
        .iter()
        .filter_map(|out| match out {
            Out::Events(events) => Some(events.len()),
            Out::Ended { .. } | Out::Past(_) | Out::Asked(_) | Out::Paused { .. } => None,
        })
        .collect();
    assert!(
        sizes.iter().all(|size| *size <= super::MAX_BATCH),
        "{sizes:?}"
    );
    assert_eq!(sizes.iter().sum::<usize>(), super::MAX_BATCH * 2 + 1);
}

/// What a writer wrote, shared with the test.
#[derive(Clone, Default)]
struct Written(std::sync::Arc<Mutex<Vec<u8>>>, bool);

impl std::io::Write for Written {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.1 {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        }
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The written text's lines.
fn written_lines(written: &Written) -> Vec<String> {
    let text = String::from_utf8(written.0.lock().unwrap().clone()).unwrap();
    text.lines().map(str::to_owned).collect()
}

#[test]
fn a_send_never_waits_and_a_full_or_closed_input_refuses_it() {
    let (input, lines) = Queue::new();
    for n in 0..MAX_WAITING {
        assert_eq!(offer(&input, Line::Text(format!("{n}\n"))), Ok(()));
    }
    assert_eq!(
        offer(&input, Line::Text("late\n".into())),
        Err(NotSent::Full)
    );
    // The writer writes them in order, and stops once the queue goes.
    let written = Written::default();
    let (kept, writer) = (
        written.clone(),
        std::thread::spawn(move || write(written, &lines)),
    );
    drop(input);
    writer.join().unwrap();
    let lines = written_lines(&kept);
    assert_eq!(lines.len(), MAX_WAITING);
    assert_eq!(lines[..2], ["0", "1"]);
    let (input, lines) = Queue::new();
    drop(lines);
    assert_eq!(
        offer(&input, Line::Text("x\n".into())),
        Err(NotSent::Closed)
    );
}

/// The answers to the CLI's requests have a place of their own: a full queue of messages never
/// refuses one, and they go in turn with the messages, the line made by the writer (ADR 0195).
#[test]
fn an_answer_has_a_place_whatever_waits_and_its_line_is_made_by_the_writer() {
    let (input, lines) = Queue::new();
    for n in 0..MAX_WAITING {
        offer(&input, Line::Text(format!("{n}\n"))).unwrap();
    }
    let allow = Reply::Allow {
        tool: "Bash".into(),
        input: json!({}),
        with: With::Nothing,
    };
    for n in 0..MAX_ANSWERS - 1 {
        let answer = Line::Answer {
            request_id: format!("q{n}"),
            reply: allow.clone(),
        };
        assert_eq!(offer(&input, answer), Ok(()));
    }
    let refusal = Line::Answer {
        request_id: "r".into(),
        reply: Reply::Refuse("oso does not answer hook_callback".into()),
    };
    assert_eq!(offer(&input, refusal), Ok(()));
    let over = Line::Answer {
        request_id: "over".into(),
        reply: allow.clone(),
    };
    assert_eq!(offer(&input, over), Err(NotSent::Full));
    assert_eq!(
        offer(&input, Line::Text("late\n".into())),
        Err(NotSent::Full)
    );
    let written = Written::default();
    let kept = written.clone();
    drop(input);
    write(written, &lines);
    let lines = written_lines(&kept);
    assert_eq!(lines.len(), MAX_WAITING + MAX_ANSWERS);
    let read = |line: &str| -> Value { serde_json::from_str(line).unwrap() };
    let first = read(&lines[MAX_WAITING]);
    assert_eq!(first["type"], "control_response");
    assert_eq!(first["response"]["request_id"], "q0");
    assert_eq!(first["response"]["response"]["behavior"], "allow");
    assert!(!lines.iter().any(|line| line.contains("toolUseID")));
    let last = read(lines.last().unwrap());
    assert_eq!(last["response"]["subtype"], "error");
}

#[test]
fn a_writer_whose_process_went_stops() {
    let (input, lines) = Queue::new();
    offer(&input, Line::Text("a\n".into())).unwrap();
    offer(&input, Line::Text("b\n".into())).unwrap();
    // It returns at the first failed write, with the queue still open.
    write(Written(std::sync::Arc::default(), true), &lines);
    drop(input);
}

/// A request is read with what it shows made off the UI thread, and handed on in its place:
/// after the events before it (ADR 0195).
#[test]
fn a_request_goes_on_with_its_block_after_the_events_before_it() {
    let line = json!({
        "type": "control_request",
        "request_id": "q1",
        "request": {
            "subtype": "can_use_tool",
            "tool_name": "Bash",
            "input": { "command": "make" },
            "tool_use_id": "t1",
        },
    })
    .to_string();
    let item = super::read::item(wire::parse(line.as_bytes()), 42);
    let Item::Asked(requested) = item else {
        panic!("a request");
    };
    assert_eq!(requested.asked.request_id, "q1");
    assert!(matches!(requested.made, Made::Call(_)));
    assert_eq!(
        requested.pid, 42,
        "its answer goes to the process that asked"
    );
    let hook = json!({ "subtype": "hook_callback" });
    let refused = json!({ "type": "control_request", "request_id": "q2", "request": hook });
    let refused = refused.to_string();
    assert!(matches!(
        super::read::item(wire::parse(refused.as_bytes()), 42),
        Item::Event(Event::Request(request)) if matches!(*request, Request::Unsupported { .. })
    ));

    let (queue, events) = mpsc::sync_channel(16);
    queue
        .send(Item::Event(Event::Other("before".into())))
        .unwrap();
    queue.send(Item::Asked(requested)).unwrap();
    queue
        .send(Item::Event(Event::Cancel(Some("q1".into()))))
        .unwrap();
    queue
        .send(Item::Ended {
            status: Some(0),
            stderr: String::new(),
        })
        .unwrap();
    let got = std::sync::Arc::new(Mutex::new(Vec::new()));
    let into = std::sync::Arc::clone(&got);
    batch(
        &events,
        Box::new(move |out| into.lock().unwrap().push(out)),
        None,
    );
    let got = std::mem::take(&mut *got.lock().unwrap());
    let order: Vec<String> = got
        .iter()
        .flat_map(|out| match out {
            Out::Events(events) => events.iter().map(|event| format!("{event:?}")).collect(),
            Out::Asked(requested) => vec![format!("asked {}", requested.asked.request_id)],
            Out::Ended { .. } => vec!["ended".to_owned()],
            Out::Past(_) | Out::Paused { .. } => vec![],
        })
        .collect();
    assert_eq!(
        order,
        [
            "Other(\"before\")",
            "asked q1",
            "Cancel(Some(\"q1\"))",
            "ended"
        ]
    );
}

/// A card carried over `oso-restart` is made again from the CLI's own line, as the reader
/// makes a live one, for the process that asked (ADR 0281); any other line is none.
#[test]
fn a_carried_ask_is_read_as_a_live_one() {
    let line = json!({
        "type": "control_request",
        "request_id": "q7",
        "request": {
            "subtype": "can_use_tool",
            "tool_name": "Bash",
            "input": { "command": "make" },
            "tool_use_id": "t7",
        },
    })
    .to_string();
    let requested = super::asked(Driver::Claude, line.as_bytes(), 42).unwrap();
    assert_eq!(
        (requested.asked.request_id.as_str(), requested.pid),
        ("q7", 42)
    );
    assert!(matches!(requested.made, Made::Call(_)));
    assert!(
        super::asked(
            Driver::Claude,
            br#"{"type":"system","subtype":"status"}"#,
            42
        )
        .is_none()
    );
}

/// On a stream through a host, each line seen is acked only after a hand-on that holds every
/// item before it, and once (ADR 0312, step 3b).
#[test]
fn a_hosts_lines_are_acked_after_they_are_handed_on() {
    let (queue, events) = mpsc::sync_channel(16);
    queue.send(Item::Event(Event::Other("a".into()))).unwrap();
    queue.send(Item::Seen(1)).unwrap();
    queue.send(Item::Seen(2)).unwrap();
    queue.send(Item::Event(Event::Other("b".into()))).unwrap();
    queue.send(Item::Seen(3)).unwrap();
    queue
        .send(Item::Ended {
            status: Some(0),
            stderr: String::new(),
        })
        .unwrap();
    let log = std::sync::Arc::new(Mutex::new(Vec::new()));
    let (into, acked) = (std::sync::Arc::clone(&log), std::sync::Arc::clone(&log));
    batch(
        &events,
        Box::new(move |out| {
            let said = match out {
                Out::Events(events) => format!("events {}", events.len()),
                Out::Ended { .. } => "ended".to_owned(),
                _ => "other".to_owned(),
            };
            into.lock().unwrap().push(said);
        }),
        Some(Box::new(move |seq| {
            acked.lock().unwrap().push(format!("ack {seq}"))
        })),
    );
    let log = std::mem::take(&mut *log.lock().unwrap());
    let acks: Vec<&String> = log.iter().filter(|said| said.starts_with("ack")).collect();
    assert_eq!(
        acks.last().map(|ack| ack.as_str()),
        Some("ack 3"),
        "{log:?}"
    );
    let last_ack = log.iter().rposition(|said| said == "ack 3").unwrap();
    let delivered: usize = log[..last_ack]
        .iter()
        .filter_map(|said| said.strip_prefix("events "))
        .map(|n| n.parse::<usize>().unwrap())
        .sum();
    assert_eq!(delivered, 2, "{log:?}");
    let mut sorted = acks.clone();
    sorted.dedup();
    assert_eq!(sorted.len(), acks.len(), "each ack once: {log:?}");
}
