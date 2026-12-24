//! A stream whose driver answers some lines itself (ADR 0341, step 6.1): its replies' place in
//! the writer's queue, and the stream's end when they are not read or the driver's memory broke.
//! Over real pipes, with the test or a shell as the agent.
//!
//! Must not depend on: `claude`, opencode, or the app.

use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::{self, Carried, Executable, Sink, Source, Spawn};
use serde_json::{Value, json};

use super::pause::Pausing;
use super::write::{Input, Line, Queue, offer, write};
use super::{Deliver, Failed, MAX_REPLIES, MAX_WAITING, NotSent, Out, Pipes, Stream};
use crate::sessions::driver::Driver;
use crate::sessions::driver::acp::connection::Sent;
use crate::sessions::driver::acp::handshake::{self, Open};
use crate::sessions::driver::acp::tests::RECORDED;
use crate::sessions::driver::event::{Event, ask};
use crate::sessions::driver::opencode::reader::{Reader, Told};
use crate::sessions::driver::request::Request;
use crate::sessions::driver::talk::Talk;

const WAIT: Duration = Duration::from_secs(10);

fn opencode() -> (Talk, Arc<Mutex<Reader>>) {
    let reader = Arc::new(Mutex::new(Reader::new("/work".to_owned(), None)));
    (Talk::Opencode(Arc::clone(&reader)), reader)
}

fn delivered() -> (Deliver, Receiver<Out>) {
    let (sent, got) = mpsc::channel();
    let deliver = move |out| {
        let _ = sent.send(out);
    };
    (Box::new(deliver), got)
}

/// A request that oso does not serve, which its driver answers itself.
fn unserved(id: usize) -> String {
    let line = json!({ "jsonrpc": "2.0", "id": id, "method": "terminal/create", "params": {} });
    format!("{line}\n")
}

/// The agent's side of an adopted stream's pipes.
struct Agent {
    reads: BufReader<File>,
    writes: File,
    _errs: File,
}

impl Agent {
    fn line(&mut self) -> Value {
        let mut line = String::new();
        self.reads.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }
}

/// What is left of `reads` until its end, which must come in time.
fn to_the_end(mut reads: BufReader<File>) -> Vec<u8> {
    let (sent, got) = mpsc::channel();
    std::thread::spawn(move || {
        let mut rest = Vec::new();
        let _ = reads.read_to_end(&mut rest);
        let _ = sent.send(rest);
    });
    got.recv_timeout(WAIT)
        .expect("the input's end in time, as the writer ends")
}

/// A stream over pipes whose process has gone, so that nothing is ever signalled.
fn adopted(talk: Talk) -> (Stream, Agent, Receiver<Out>) {
    let pair = || {
        let (read, write) = std::io::pipe().unwrap();
        let file = |end: OwnedFd| File::from(end);
        (file(read.into()), file(write.into()))
    };
    let ((reads, stdin), (stdout, writes), (stderr, errs)) = (pair(), pair(), pair());
    let pipes = Pipes {
        stdin,
        stdout,
        stderr,
    };
    let gone = Carried::new(std::process::id(), SystemTime::UNIX_EPOCH);
    let (deliver, got) = delivered();
    let stream = Stream::adopt(talk, gone, pipes, Vec::new(), deliver).unwrap();
    let agent = Agent {
        reads: BufReader::new(reads),
        writes,
        _errs: errs,
    };
    (stream, agent, got)
}

/// `script` run by a shell, in a session of its own as an agent is.
fn shell(script: &str) -> process::Child {
    let args = [OsString::from("-c"), OsString::from(script)];
    process::spawn(&Spawn {
        executable: &Executable::absolute("/bin/sh").unwrap(),
        args: &args,
        cwd: Some(&std::env::temp_dir()),
        project: None,
        inherit: &[],
        stdin: Source::Piped,
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: true,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap()
}

/// What was handed on until the stream's end.
fn until_the_end(got: &Receiver<Out>) -> Vec<Out> {
    let until = Instant::now() + WAIT;
    let mut outs = Vec::new();
    loop {
        let left = until.saturating_duration_since(Instant::now());
        let out = got.recv_timeout(left).expect("the end in time");
        let ended = matches!(out, Out::Ended { .. });
        outs.push(out);
        if ended {
            return outs;
        }
    }
}

/// Each event handed on, in order, a call's request as the event it was read as.
fn events(outs: Vec<Out>) -> Vec<Event> {
    let of = |out| match out {
        Out::Events(events) => events,
        Out::Asked(asked) => vec![Event::Request(Box::new(ask::Request::Asked(asked.asked)))],
        _ => Vec::new(),
    };
    outs.into_iter().flat_map(of).collect()
}

/// The recorded lines give through a stream what the reader gives of them alone, and the lines
/// written are the handshake's and the message's.
#[test]
fn recorded_lines_go_through_a_stream_as_the_reader_reads_them() {
    let mut alone = Reader::new("/work".to_owned(), None);
    let mut told = Vec::new();
    for (n, line) in RECORDED.lines().enumerate() {
        match n {
            0 => drop(alone.send(Sent::Initialize, |_| String::new()).unwrap()),
            1 => drop(alone.send(Sent::Open, |_| String::new()).unwrap()),
            2 => drop(alone.send(Sent::Prompt, |_| String::new()).unwrap()),
            _ => {}
        }
        told.extend(alone.read(line.as_bytes()).told);
    }
    let told: Vec<Event> = (told.into_iter())
        .map(|told| match told {
            Told::Event(event) => event,
            Told::Own(own) => Event::Opencode(Box::new(own)),
        })
        .collect();

    let (talk, reader) = opencode();
    let (stream, mut agent, got) = adopted(talk);
    let mut lines = RECORDED.lines();
    let mut say = |agent: &mut Agent| writeln!(agent.writes, "{}", lines.next().unwrap()).unwrap();
    stream.request(0, Request::Initialize).unwrap();
    assert_eq!(agent.line()["method"], "initialize");
    let open = |id| handshake::open(id, Open::New, "/work");
    reader.lock().unwrap().send(Sent::Open, open).unwrap();
    say(&mut agent);
    say(&mut agent);
    let until = Instant::now() + WAIT;
    while reader.lock().unwrap().session().is_none() {
        assert!(Instant::now() < until, "no session in time");
        std::thread::sleep(Duration::from_millis(2));
    }
    stream.send("write it").unwrap();
    assert_eq!(agent.line()["method"], "session/prompt");
    assert_eq!(stream.send("more"), Err(NotSent::Unable));
    for _ in 2..RECORDED.lines().count() {
        say(&mut agent);
    }
    drop(agent.writes);
    assert_eq!(events(until_the_end(&got)), told);
    assert_eq!(stream.failed(), None);
}

/// A reply has a place whatever messages wait, and they go in turn.
#[test]
fn a_reply_has_a_place_whatever_messages_wait() {
    let (queue, lines) = Queue::new();
    let input = Input::new(queue);
    for n in 0..MAX_WAITING {
        input.made(|| Some(format!("{n}\n"))).unwrap();
    }
    let unmade = input.made(|| panic!("a line with no place is not made"));
    assert_eq!(unmade, Err(NotSent::Full));
    let replies = input.replies();
    for _ in 0..MAX_REPLIES {
        assert_eq!(replies.offer("reply\n".into()), Ok(()));
    }
    assert_eq!(replies.offer("over\n".into()), Err(NotSent::Full));
    input.close();
    assert_eq!(replies.offer("late\n".into()), Err(NotSent::Closed));
    let mut written = Vec::new();
    write(
        Driver::Claude,
        &mut written,
        &lines,
        &Pausing::new(Vec::new()),
        |_| None,
    );
    let written = String::from_utf8(written).unwrap();
    assert_eq!(written.lines().count(), MAX_WAITING + MAX_REPLIES);
    assert!(written.starts_with("0\n1\n") && written.ends_with("reply\n"));
}

/// A line that could not be made gives its place back.
#[test]
fn a_line_that_is_not_made_keeps_no_place() {
    let (queue, _lines) = Queue::new();
    let input = Input::new(queue);
    for _ in 0..=MAX_WAITING {
        assert_eq!(input.made(|| None), Err(NotSent::Unable));
    }
    assert_eq!(input.made(|| Some("go\n".into())), Ok(()));
}

/// An agent's input that says when a write starts, and holds it until it is let go.
struct Held(Sender<()>, Receiver<()>);

impl Write for Held {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        let _ = self.0.send(());
        let _ = self.1.recv();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A reply counts until it is written: one the writer has taken, and that the process does not
/// read, still has its place.
#[test]
fn a_reply_taken_but_not_written_still_counts() {
    let (queue, lines) = Queue::new();
    for _ in 0..MAX_REPLIES {
        offer(&queue, Line::Reply("reply\n".into())).unwrap();
    }
    let ((starts, started), (lets, let_go)) = (mpsc::channel(), mpsc::channel());
    let writer = std::thread::spawn(move || {
        let held = Held(starts, let_go);
        write(
            Driver::Claude,
            held,
            &lines,
            &Pausing::new(Vec::new()),
            |_| None,
        );
    });
    started.recv_timeout(WAIT).unwrap();
    let over = || offer(&queue, Line::Reply("over\n".into()));
    assert_eq!(over(), Err(NotSent::Full), "the first is not written yet");
    lets.send(()).unwrap();
    // The second write starts once the first has ended.
    started.recv_timeout(WAIT).unwrap();
    assert_eq!(over(), Ok(()));
    drop((queue, lets));
    writer.join().unwrap();
}

/// A process that asks and does not read is ended, and the stream says why.
#[test]
fn an_agent_that_does_not_read_its_replies_is_ended_with_the_reason() {
    let line = unserved(1);
    let child = shell(&format!("while :; do echo '{}'; done", line.trim_end()));
    let (deliver, got) = delivered();
    let stream = Stream::run(opencode().0, child, None, deliver).unwrap();
    until_the_end(&got);
    assert_eq!(stream.failed(), Some(Failed::NotReading));
    assert_eq!(stream.pid(), None, "it was reaped");
    assert_eq!(stream.send("late"), Err(NotSent::Closed));
}

/// Leaves `reader` as a thread that panicked while it changed it does.
fn poison(reader: Arc<Mutex<Reader>>) {
    let poisoned = std::thread::spawn(move || {
        let _held = reader.lock().unwrap();
        panic!("while it changes");
    });
    assert!(poisoned.join().is_err());
}

/// A driver whose memory broke reads no more: the stream ends at the next line, and says why.
#[test]
fn a_broken_driver_ends_the_stream_at_a_line_with_the_reason() {
    let (talk, reader) = opencode();
    let (stream, mut agent, got) = adopted(talk);
    poison(reader);
    write!(agent.writes, "{}", unserved(1)).unwrap();
    let read = events(until_the_end(&got));
    assert_eq!(read, Vec::new());
    assert_eq!(stream.failed(), Some(Failed::Broken));
}

/// It ends at a send too, as the agent may be silent.
#[test]
fn a_broken_driver_ends_a_silent_process_at_a_send() {
    let (talk, reader) = opencode();
    let (deliver, got) = delivered();
    let stream = Stream::run(talk, shell("exec sleep 60"), None, deliver).unwrap();
    poison(reader);
    assert_eq!(stream.send("go"), Err(NotSent::Unable));
    until_the_end(&got);
    assert_eq!(stream.failed(), Some(Failed::Broken));
    assert_eq!(stream.pid(), None);
}

/// Closing the input ends the writer though the reading thread lives and has replies to give;
/// that thread reads on, and its late replies are no failure.
#[test]
fn a_closed_input_ends_the_writer_while_the_reader_has_replies() {
    let (stream, mut agent, got) = adopted(opencode().0);
    write!(agent.writes, "{}", unserved(1)).unwrap();
    assert_eq!(agent.line()["id"], 1);
    stream.close_input();
    assert_eq!(to_the_end(agent.reads), b"");
    for id in 0..=MAX_REPLIES {
        write!(agent.writes, "{}", unserved(id)).unwrap();
    }
    drop(agent.writes);
    let read = events(until_the_end(&got));
    assert_eq!(read.len(), MAX_REPLIES + 2);
    assert_eq!(stream.failed(), None);
}

/// A stream that is dropped closes its input, as the reading thread does not keep it open.
#[test]
fn a_dropped_stream_closes_the_input_while_the_reader_lives() {
    let (stream, agent, _got) = adopted(opencode().0);
    drop(stream);
    assert_eq!(to_the_end(agent.reads), b"");
}

/// Sends and replies made at once by two threads each go whole, and once.
#[test]
fn sends_and_replies_at_once_each_go_whole_and_once() {
    const EACH: usize = 400;
    let (stream, agent, _got) = adopted(opencode().0);
    let Agent {
        reads,
        mut writes,
        _errs,
    } = agent;
    let answered = Arc::new(AtomicUsize::new(0));
    let read = Arc::clone(&answered);
    let asking = std::thread::spawn(move || {
        for id in 0..EACH {
            // No more at once than have a place.
            while id >= answered.load(Ordering::Acquire) + MAX_REPLIES / 2 {
                std::thread::yield_now();
            }
            write!(writes, "{}", unserved(id)).unwrap();
        }
        writes
    });
    let reading = std::thread::spawn(move || {
        let mut ids = [Vec::new(), Vec::new()];
        for line in reads.lines().take(EACH + 60) {
            let line: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let own = usize::from(line["method"] == "initialize");
            ids[own].push(line["id"].as_u64().unwrap());
            read.store(ids[0].len(), Ordering::Release);
        }
        ids
    });
    let mut sent = 0;
    while sent < 60 {
        match stream.request(0, Request::Initialize) {
            Ok(()) => sent += 1,
            Err(NotSent::Full) => std::thread::yield_now(),
            Err(e) => panic!("{e:?}"),
        }
    }
    let _writes = asking.join().unwrap();
    let [replies, requests] = reading.join().unwrap();
    assert!(replies.into_iter().eq(0..EACH as u64));
    assert!(requests.into_iter().eq(1..=60));
    assert_eq!(stream.failed(), None);
}
