//! A native session's stream paused for `oso-restart`, resumed, and adopted by the instance
//! that takes it over (ADR 0281), over real pipes: `cat` stands in for the CLI, echoing each
//! line it is written, or the test writes the CLI's side itself.
//!
//! Must not depend on: `claude`, or the app.

use std::ffi::OsString;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

use oso_platform::process::{self, Carried, Executable, Sink, Source, Spawn};

use super::super::{MAX_MESSAGE, Out, Pipes, Stream};
use crate::sessions::driver::Driver;

/// How long a test waits for what must come.
const WAIT: Duration = Duration::from_secs(5);
/// How long a test waits to see that nothing comes.
const QUIET: Duration = Duration::from_millis(300);

/// `cat`, in a session of its own as the CLI is, its standard streams piped.
fn cat() -> process::Child {
    let sh = Executable::absolute("/bin/sh").unwrap();
    let args = [OsString::from("-c"), OsString::from("exec cat")];
    process::spawn(&Spawn {
        executable: &sh,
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

/// What a stream hands on, and where it goes.
fn delivered() -> (super::super::Deliver, Receiver<Out>) {
    let (sent, got) = mpsc::channel();
    (
        Box::new(move |out| {
            let _ = sent.send(out);
        }),
        got,
    )
}

/// The texts of the events next handed on until `done` says so of all of them; panics past
/// [`WAIT`] or at anything but events.
fn events_until(got: &Receiver<Out>, done: impl Fn(&[String]) -> bool) -> Vec<String> {
    let until = Instant::now() + WAIT;
    let mut texts = Vec::new();
    while !done(&texts) {
        let left = until.saturating_duration_since(Instant::now());
        match got.recv_timeout(left).expect("events in time") {
            Out::Events(events) => texts.extend(events.iter().map(|event| format!("{event:?}"))),
            other => panic!("not events: {other:?}"),
        }
    }
    texts
}

/// The next report, which must be the pause: its `rest`.
fn paused(got: &Receiver<Out>) -> Vec<u8> {
    match got.recv_timeout(WAIT).expect("a pause in time") {
        Out::Paused { rest, .. } => rest,
        other => panic!("not the pause: {other:?}"),
    }
}

fn says(texts: &[String], word: &str) -> usize {
    texts.iter().filter(|text| text.contains(word)).count()
}

/// The CLI's side of pipes for a stream to adopt: what it reads, writes and writes as errors.
struct Cli {
    stdin: File,
    stdout: File,
    stderr: File,
}

/// Pipes for a stream to adopt, and the CLI's side of them.
fn pipes() -> (Pipes, Cli) {
    // Each pipe's read end, then its write end.
    let pair = || {
        let (read, write) = std::io::pipe().unwrap();
        (
            File::from(OwnedFd::from(read)),
            File::from(OwnedFd::from(write)),
        )
    };
    let ((cli_reads, stdin), (stdout, cli_writes), (stderr, cli_errs)) = (pair(), pair(), pair());
    let cli = Cli {
        stdin: cli_reads,
        stdout: cli_writes,
        stderr: cli_errs,
    };
    (
        Pipes {
            stdin,
            stdout,
            stderr,
        },
        cli,
    )
}

/// A process that has gone: this one, by a start time it never had. It is never signalled.
fn gone() -> Carried {
    Carried::new(std::process::id(), SystemTime::UNIX_EPOCH)
}

#[test]
fn a_pause_comes_after_every_event_before_it_and_a_resume_loses_nothing() {
    let (deliver, got) = delivered();
    let stream = Stream::run(Driver::Claude, cat(), None, deliver).unwrap();
    stream.send("alpha").unwrap();
    // `initialize`, then the message, echoed.
    let before = events_until(&got, |texts| says(texts, "alpha") == 1);
    assert_eq!(says(&before, "initialize"), 1, "{before:?}");
    stream.pause().unwrap();
    assert_eq!(paused(&got), b"");
    // What is sent while it is paused waits: nothing is written or read.
    stream.send("bravo").unwrap();
    assert!(got.recv_timeout(QUIET).is_err(), "nothing while paused");
    stream.resume();
    let after = events_until(&got, |texts| says(texts, "bravo") == 1);
    assert_eq!(says(&after, "alpha"), 0, "nothing is read twice");
    stream.kill();
}

#[test]
fn a_pause_part_way_through_a_line_hands_on_the_part_and_a_resume_reads_it_whole() {
    let (deliver, got) = delivered();
    let (pipes, mut cli) = pipes();
    let stream = Stream::adopt(Driver::Claude, gone(), pipes, Vec::new(), deliver).unwrap();
    let line = br#"{"type":"system","subtype":"status","said":"whole"}"#;
    let (part, end) = line.split_at(20);
    cli.stdout.write_all(part).unwrap();
    std::thread::sleep(QUIET);
    stream.pause().unwrap();
    assert_eq!(paused(&got), part, "the part read past the last whole line");
    stream.resume();
    cli.stdout.write_all(end).unwrap();
    cli.stdout.write_all(b"\n").unwrap();
    let read = events_until(&got, |texts| !texts.is_empty());
    assert_eq!(read.len(), 1, "{read:?}");
    assert_eq!(says(&read, "Unreadable"), 0, "{read:?}");
    drop((cli.stdout, cli.stderr));
    assert!(matches!(
        got.recv_timeout(WAIT),
        Ok(Out::Ended { status: None, .. })
    ));
}

#[test]
fn the_writer_writes_what_waits_before_the_readers_stop() {
    let (deliver, got) = delivered();
    let (pipes, mut cli) = pipes();
    let stream = Stream::adopt(Driver::Claude, gone(), pipes, Vec::new(), deliver).unwrap();
    // More than a pipe holds: the writer waits for the CLI to read.
    let message = "x".repeat(MAX_MESSAGE / 2);
    for _ in 0..8 {
        stream.send(&message).unwrap();
    }
    stream.pause().unwrap();
    assert!(
        got.recv_timeout(QUIET).is_err(),
        "no pause while input waits"
    );
    let reading = std::thread::spawn(move || {
        let mut read = Vec::new();
        let mut chunk = [0_u8; 1 << 16];
        while read.iter().filter(|byte| **byte == b'\n').count() < 8 {
            let n = cli.stdin.read(&mut chunk).unwrap();
            read.extend_from_slice(&chunk[..n]);
        }
        (cli, read.len())
    });
    assert_eq!(paused(&got), b"");
    let (cli, _) = reading.join().unwrap();
    stream.resume();
    drop(cli);
    assert!(matches!(got.recv_timeout(WAIT), Ok(Out::Ended { .. })));
}

#[test]
fn the_pipes_are_copied_once_and_only_while_paused() {
    let (deliver, got) = delivered();
    let (pipes, cli) = pipes();
    let stream = Stream::adopt(Driver::Claude, gone(), pipes, Vec::new(), deliver).unwrap();
    assert!(stream.take_pipes().is_none(), "not while it runs");
    stream.pause().unwrap();
    paused(&got);
    let copies = stream.take_pipes().expect("copies once paused");
    assert!(stream.take_pipes().is_none(), "once");
    stream.resume();
    assert!(stream.take_pipes().is_none(), "not once resumed");
    // The copies are the stream's pipes: what the CLI writes reads through the copy.
    let Cli {
        mut stdout,
        stdin,
        stderr,
    } = cli;
    drop(copies.stdin);
    let mut copy = copies.stdout;
    stream.pause().unwrap();
    paused(&got);
    stdout.write_all(b"read by the copy\n").unwrap();
    let mut read = [0_u8; 17];
    copy.read_exact(&mut read).unwrap();
    assert_eq!(&read, b"read by the copy\n");
    stream.resume();
    drop((stdout, stdin, stderr, copy, copies.stderr));
    assert!(matches!(got.recv_timeout(WAIT), Ok(Out::Ended { .. })));
}

#[test]
fn a_stream_adopted_from_a_paused_one_reads_its_rest_and_writes_to_the_same_process() {
    let (deliver, old_got) = delivered();
    let child = cat();
    let pid = child.id();
    let old = Stream::run(Driver::Claude, child, None, deliver).unwrap();
    old.send("alpha").unwrap();
    events_until(&old_got, |texts| says(texts, "alpha") == 1);
    old.pause().unwrap();
    let rest = paused(&old_got);
    let pipes = old.take_pipes().unwrap();
    let started = process::start_time(pid).unwrap().unwrap();
    let (deliver, got) = delivered();
    let new = Stream::adopt(
        Driver::Claude,
        Carried::new(pid, started),
        pipes,
        rest,
        deliver,
    )
    .unwrap();
    assert_eq!(new.pid(), Some(pid));
    new.send("bravo").unwrap();
    let read = events_until(&got, |texts| says(texts, "bravo") == 1);
    assert_eq!(says(&read, "alpha"), 0, "nothing is read twice: {read:?}");
    assert!(
        old_got.recv_timeout(QUIET).is_err(),
        "the old stream reads nothing"
    );
    // The new stream signals the process it adopted, checking that it is the one carried.
    new.kill();
    // Only its parent, the old stream, can reap it; then the new one sees it has gone.
    old.kill();
    assert!(matches!(old_got.recv_timeout(WAIT), Ok(Out::Ended { .. })));
    assert!(matches!(
        got.recv_timeout(WAIT),
        Ok(Out::Ended { status: None, .. })
    ));
    assert_eq!(new.pid(), None);
}

#[test]
fn a_stop_during_a_pause_ends_the_stream() {
    let (deliver, got) = delivered();
    let stream = Stream::run(Driver::Claude, cat(), None, deliver).unwrap();
    events_until(&got, |texts| says(texts, "initialize") == 1);
    stream.pause().unwrap();
    paused(&got);
    stream.stop();
    assert!(matches!(got.recv_timeout(WAIT), Ok(Out::Ended { .. })));
    assert_eq!(stream.pause(), Err(super::super::NotSent::Closed));
}

#[test]
fn only_pipes_are_adopted() {
    let (deliver, _got) = delivered();
    let (mut pipes, _cli) = pipes();
    pipes.stderr = File::open("/dev/null").unwrap();
    let refused = Stream::adopt(Driver::Claude, gone(), pipes, Vec::new(), deliver).unwrap_err();
    assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
}
