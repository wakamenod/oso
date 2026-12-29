//! A stream through a host, against a host played in this process: its side of the connection
//! read and written here, and a stand-in process for the host itself, which a kill signals.
//!
//! Must not depend on: a built host, the person's state or private directory: one test, run by
//! hand, starts a built host with scratch ones.

use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use oso_platform::control::ControlStream;
use oso_platform::process::{self, Child, Executable, Sink, Source, Spawn};
use oso_session_host::wire::{
    End, FromHost, Kind, Line, Signal as HostSignal, ToHost, read_frame, write_frame,
};

use super::{ClaudeStart, Connected, Input, connect};
use crate::sessions::driver::Lines;
use crate::sessions::driver::event::Event;
use crate::sessions::stream::{Out, Stream};

mod opencode;
mod written;

/// How long a test waits for a frame or an end.
const PATIENCE: Duration = Duration::from_secs(10);
/// `claude`'s id, as the host played here says.
const CLAUDE: u32 = 4242;
const INIT: &str = r#"{"type":"system","subtype":"init","cwd":"/w","session_id":"s","model":"m"}"#;

/// A stream through the host played here, with what it handed on.
struct Played {
    stream: Stream,
    /// The host's side of the connection.
    host: ControlStream,
    /// The stand-in for the host's process.
    process: Arc<Mutex<Child>>,
    outs: Arc<Mutex<Vec<Out>>>,
}

impl Drop for Played {
    fn drop(&mut self) {
        let mut process = super::lock(&self.process);
        let _ = process.kill();
        let _ = process.wait();
    }
}

pub(super) fn stand_in() -> Child {
    process::spawn(&Spawn {
        executable: &Executable::absolute("/bin/sleep").unwrap(),
        args: &["60".into()],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap()
}

fn played(first: Option<&str>) -> Played {
    let (ours, host) = ControlStream::pair().unwrap();
    host.set_read_timeout(Some(PATIENCE)).unwrap();
    let process = Arc::new(Mutex::new(stand_in()));
    let outs = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&outs);
    let connected = Connected {
        host: super::Host::Child(Arc::clone(&process)),
        connection: ours,
        claude: CLAUDE,
        // No process started then: a signal by `Carried`'s rules reaches none.
        claude_started: std::time::UNIX_EPOCH,
    };
    let stream = Stream::through(
        Lines::Claude,
        connected,
        first,
        Box::new(move |out| into.lock().unwrap().push(out)),
    )
    .unwrap();
    Played {
        stream,
        host,
        process,
        outs,
    }
}

/// Whether `done` holds within [`PATIENCE`], looked at every 10 ms. The patience is counted in
/// looks, not by the clock, so that a pause of the whole test process is not taken for the
/// stream's: its threads have their turn after it before the next look.
fn eventually(done: impl Fn() -> bool) -> bool {
    const EVERY: Duration = Duration::from_millis(10);
    let looks = PATIENCE.as_millis() / EVERY.as_millis();
    for _ in 0..looks {
        if done() {
            return true;
        }
        std::thread::sleep(EVERY);
    }
    done()
}

fn frame(host: &mut ControlStream) -> ToHost {
    let body = read_frame(host).unwrap().expect("a frame");
    ToHost::from_body(&body).unwrap()
}

/// The frames oso sends until one `until` takes, that one last.
fn frames_until(host: &mut ControlStream, until: impl Fn(&ToHost) -> bool) -> Vec<ToHost> {
    let mut frames = Vec::new();
    loop {
        let next = frame(host);
        let done = until(&next);
        frames.push(next);
        if done {
            return frames;
        }
    }
}

fn line(host: &mut ControlStream, seq: u64, kind: Kind, bytes: &str) {
    let line = FromHost::Line(Line {
        seq,
        kind,
        bytes: bytes.as_bytes().to_vec(),
    });
    write_frame(host, &line.to_bytes()).unwrap();
}

fn events(outs: &Mutex<Vec<Out>>) -> usize {
    (outs.lock().unwrap().iter())
        .map(|out| match out {
            Out::Events(events) => events.len(),
            _ => 0,
        })
        .sum()
}

fn input_text(frame: &ToHost) -> String {
    match frame {
        ToHost::Input(line) => String::from_utf8(line.clone()).unwrap(),
        other => panic!("not an input: {other:?}"),
    }
}

/// `initialize` goes first, then the first message, each one input frame with no newline.
#[test]
fn the_stream_writes_initialize_then_the_first_message() {
    let mut played = played(Some("hello there"));
    let initialize = input_text(&frame(&mut played.host));
    assert!(
        initialize.contains(r#""subtype":"initialize""#),
        "{initialize}"
    );
    assert!(!initialize.ends_with('\n'));
    let first = input_text(&frame(&mut played.host));
    assert!(first.contains("hello there"), "{first}");
}

/// Each line is acked only once the app has it, and each line kept is pinned before its ack;
/// a line kept no longer is unpinned (ADR 0312, step 3, question 1).
#[test]
fn lines_are_acked_once_handed_on_and_kept_ones_pinned() {
    let mut played = played(None);
    let _initialize = frame(&mut played.host);
    line(&mut played.host, 1, Kind::Out, INIT);
    line(&mut played.host, 2, Kind::Err, "warning");
    line(&mut played.host, 3, Kind::Out, r#"{"type":"other"}"#);
    let frames = frames_until(&mut played.host, |frame| *frame == ToHost::Ack(3));
    assert_eq!(
        events(&played.outs),
        2,
        "both events were handed on before the ack"
    );
    let pinned = frames.iter().position(|frame| *frame == ToHost::Pin(1));
    assert!(pinned.is_some_and(|at| at < frames.len() - 1), "{frames:?}");

    line(
        &mut played.host,
        4,
        Kind::Out,
        &INIT.replace(r#""m""#, r#""n""#),
    );
    let frames = frames_until(&mut played.host, |frame| *frame == ToHost::Ack(4));
    assert!(frames.contains(&ToHost::Pin(4)), "{frames:?}");
    assert!(frames.contains(&ToHost::Unpin(1)), "{frames:?}");
}

/// The log's floor is the line that wrote a turn's first message: not `initialize`, not a
/// message sent while the turn runs, and again once a result ended it (ADR 0312, step 4a).
#[test]
fn the_floor_is_each_turns_first_message() {
    let mut played = played(None);
    let _initialize = frame(&mut played.host);
    let message = |text: &str| crate::sessions::driver::claude::wire::user_message(text);
    line(
        &mut played.host,
        1,
        Kind::In,
        r#"{"type":"control_request"}"#,
    );
    line(&mut played.host, 2, Kind::In, message("first").trim_end());
    line(
        &mut played.host,
        3,
        Kind::In,
        message("while it runs").trim_end(),
    );
    line(
        &mut played.host,
        4,
        Kind::Out,
        r#"{"type":"result","subtype":"success"}"#,
    );
    line(&mut played.host, 5, Kind::In, message("next").trim_end());
    let frames = frames_until(&mut played.host, |frame| *frame == ToHost::Ack(5));
    let floors: Vec<&ToHost> = (frames.iter())
        .filter(|frame| matches!(frame, ToHost::Floor(_)))
        .collect();
    assert_eq!(floors, [&ToHost::Floor(2), &ToHost::Floor(5)], "{frames:?}");
}

/// What the app says of the session goes to its host as the blob, in place of the last.
#[test]
fn the_blob_is_kept_in_the_host() {
    let mut played = played(None);
    let _initialize = frame(&mut played.host);
    played.stream.keep_in_host(b"later".to_vec());
    let frames = frames_until(&mut played.host, |frame| matches!(frame, ToHost::Blob(_)));
    assert_eq!(frames.last(), Some(&ToHost::Blob(b"later".to_vec())));
}

/// A stream over a host an earlier oso left, as `found` starts one: what the host played
/// here replays, `lines`, is read before the stream starts, the log's floor `floor`.
fn attached(lines: &[(u64, Kind, &str)], floor: u64) -> Played {
    let (mut ours, mut host) = ControlStream::pair().unwrap();
    host.set_read_timeout(Some(PATIENCE)).unwrap();
    for (seq, kind, bytes) in lines {
        line(&mut host, *seq, *kind, bytes);
    }
    let replay = super::replay::read(Lines::Claude, &mut ours, floor, Vec::new()).unwrap();
    let process = Arc::new(Mutex::new(stand_in()));
    let outs = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&outs);
    let connected = Connected {
        host: super::Host::Child(Arc::clone(&process)),
        connection: ours,
        claude: CLAUDE,
        // No process started then: a signal by `Carried`'s rules reaches none.
        claude_started: std::time::UNIX_EPOCH,
    };
    let deliver = Box::new(move |out| into.lock().unwrap().push(out));
    let stream = Stream::start_through(
        Lines::Claude.into(),
        connected,
        super::replay::Before::Claude(replay),
        deliver,
    )
    .unwrap();
    Played {
        stream,
        host,
        process,
        outs,
    }
}

/// Of a replay, only the ask still open becomes a card, and the person's message the oso
/// before wrote is handed on as written; every line is acked, nothing written to `claude`.
#[test]
fn a_replay_hands_on_only_what_is_still_open() {
    use super::replay::tests::{answer, ask};
    let message = crate::sessions::driver::claude::wire::user_message("first");
    let (old, answered, open) = (ask("old"), ask("answered"), ask("open"));
    let answer = answer("answered");
    let mut played = attached(
        &[
            (1, Kind::Out, INIT),
            (2, Kind::Out, &old),
            (3, Kind::In, message.trim_end()),
            (4, Kind::Out, &answered),
            (5, Kind::In, &answer),
            (6, Kind::Out, &open),
        ],
        3,
    );
    let frames = frames_until(&mut played.host, |frame| *frame == ToHost::Ack(6));
    assert!(
        !frames.iter().any(|frame| matches!(frame, ToHost::Input(_))),
        "{frames:?}"
    );
    let outs = played.outs.lock().unwrap();
    let asked: Vec<&str> = (outs.iter())
        .filter_map(|out| match out {
            Out::Asked(requested) => Some(requested.asked.request_id.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(asked, ["open"]);
    let wrote = (outs.iter())
        .filter_map(|out| match out {
            Out::Events(events) => Some(events),
            _ => None,
        })
        .flatten()
        .filter(|event| matches!(event, Event::Wrote(text) if text == "first"))
        .count();
    assert_eq!(wrote, 1);
}

/// An interrupt reaches `claude` alone, a stop closes its input and signals its group, the two
/// in either order, as with a pipe; its end comes with its code, and is acked once handed on.
#[test]
fn signals_go_as_frames_and_the_end_comes_with_its_code() {
    let mut played = played(None);
    let _initialize = frame(&mut played.host);
    assert_eq!(played.stream.pid(), Some(CLAUDE));
    played.stream.interrupt();
    assert_eq!(
        frame(&mut played.host),
        ToHost::Signal {
            signal: HostSignal::Interrupt,
            group: false
        }
    );
    played.stream.stop();
    let mut frames = [frame(&mut played.host), frame(&mut played.host)];
    frames.sort_by_key(|frame| matches!(frame, ToHost::Signal { .. }));
    assert_eq!(
        frames,
        [
            ToHost::CloseInput,
            ToHost::Signal {
                signal: HostSignal::Terminate,
                group: true
            }
        ]
    );
    line(&mut played.host, 7, Kind::End(End::Code(3)), "");
    let _ = frames_until(&mut played.host, |frame| *frame == ToHost::Ack(7));
    // The batch that saw the end line may ack it on its deadline, just before the end goes,
    // and the reader marks it reaped just after.
    let ended = || {
        let last = played.outs.lock().unwrap();
        matches!(last.last(), Some(Out::Ended { .. })) && played.stream.pid().is_none()
    };
    assert!(eventually(ended), "no end");
    assert!(matches!(
        played.outs.lock().unwrap().last(),
        Some(Out::Ended {
            status: Some(3),
            ..
        })
    ));
    assert_eq!(played.stream.pid(), None, "the host reaped it");
    assert!(!played.stream.host_crashed(), "an end said is no crash");
}

/// A connection that ends with no end says one with no status. The host's end is shut down
/// while the stream may still write its `initialize`: macOS then sometimes does not wake the
/// read already waiting, and the stream sees the end at its next read, `LOOK_AGAIN` later.
#[test]
fn a_connection_gone_ends_the_stream() {
    let played = played(None);
    played.host.shutdown();
    let ended = || matches!(played.outs.lock().unwrap().last(), Some(Out::Ended { .. }));
    assert!(eventually(ended), "no end");
    assert!(matches!(
        played.outs.lock().unwrap().last(),
        Some(Out::Ended { status: None, .. })
    ));
    // The host still runs: it let this oso go, and is no crash.
    assert!(!played.stream.host_crashed());
}

/// A host whose process ended with no end of `claude`'s said crashed (ADR 0312, section 9): the
/// stream says so before its end is handed on. Its `claude` here is no process that started
/// when the host said, so the check 5 s later signals nothing.
#[test]
fn a_host_gone_with_no_end_said_crashed() {
    let played = played(None);
    {
        let mut process = super::lock(&played.process);
        process.kill().unwrap();
        let _ = process.wait();
    }
    played.host.shutdown();
    let ended = || matches!(played.outs.lock().unwrap().last(), Some(Out::Ended { .. }));
    assert!(eventually(ended), "no end");
    assert!(played.stream.host_crashed());
}

/// As oso exits, the host is sent `SIGTERM`, which it ends `claude` at (question 3).
#[test]
fn a_kill_sends_the_host_sigterm() {
    use std::os::unix::process::ExitStatusExt as _;
    let played = played(None);
    played.stream.kill();
    let status = super::lock(&played.process).wait().unwrap();
    assert_eq!(status.signal(), Some(15));
}

/// As a restart's exit lets the host go, it is sent `Detach` and no signal, and `claude`'s
/// input stays open (ADR 0312, step 5).
#[test]
fn a_detach_lets_the_host_go_signalling_nothing() {
    let mut played = played(None);
    played.stream.detach();
    let frames = frames_until(&mut played.host, |frame| *frame == ToHost::Detach);
    assert!(
        !frames.iter().any(|frame| matches!(
            frame,
            ToHost::CloseInput | ToHost::Signal { .. } | ToHost::Stop
        )),
        "{frames:?}"
    );
    assert!(matches!(super::lock(&played.process).try_wait(), Ok(None)));
}

/// Whole lines go one a frame, a line written in pieces once whole, and the input's end
/// closes `claude`'s.
#[test]
fn input_goes_in_whole_lines_and_its_end_closes_claudes() {
    use std::io::Write as _;
    let (frames, sent) = std::sync::mpsc::channel();
    let mut input = Input {
        frames,
        line: Vec::new(),
    };
    input.write_all(b"one\ntw").unwrap();
    input.write_all(b"o\nthree\n").unwrap();
    drop(input);
    let sent: Vec<ToHost> = (sent.iter())
        .map(|bytes| ToHost::from_body(&bytes[4..]).unwrap())
        .collect();
    assert_eq!(
        sent,
        [
            ToHost::Input(b"one".to_vec()),
            ToHost::Input(b"two".to_vec()),
            ToHost::Input(b"three".to_vec()),
            ToHost::CloseInput,
        ]
    );
}

pub(super) fn scratch() -> std::path::PathBuf {
    use std::os::unix::fs::DirBuilderExt as _;
    (0..)
        .map(|n| std::env::temp_dir().join(format!("osh-oso-{}-{n}", std::process::id())))
        .find(|path| std::fs::DirBuilder::new().mode(0o700).create(path).is_ok())
        .unwrap()
}

pub(super) fn start_for<'a>(
    program: &'a Executable,
    state_dir: &'a std::path::Path,
) -> ClaudeStart<'a> {
    ClaudeStart {
        program,
        args: &[],
        directory: std::path::Path::new("/"),
        project: None,
        inherit: &[],
        set: &[],
        session: "s",
        state_dir,
        blob: b"blob",
    }
}

/// The start carries the blob, for the next oso (ADR 0312, step 4a).
#[test]
fn the_start_carries_the_blob() {
    let scratch = scratch();
    let cat = Executable::absolute("/bin/cat").unwrap();
    let spec = super::spec(&start_for(&cat, &scratch)).unwrap();
    assert_eq!(spec.blob, b"blob");
    let _ = std::fs::remove_dir_all(&scratch);
}

/// What is not a host, or ends before its hello, starts nothing: the session starts as
/// before. How its going shows depends on the system and on when it went: an end of the
/// connection; on Linux, a reset, as it closed with the start unread; or a broken pipe, had it
/// gone before the start was written. oso takes each alike, and only logs which.
#[test]
fn no_hello_is_an_error() {
    let scratch = scratch();
    let cat = Executable::absolute("/bin/cat").unwrap();
    let not_a_host = Executable::absolute("/usr/bin/true").unwrap();
    let error = connect(&not_a_host, &start_for(&cat, &scratch)).unwrap_err();
    let gone = [
        io::ErrorKind::UnexpectedEof,
        io::ErrorKind::ConnectionReset,
        io::ErrorKind::BrokenPipe,
    ];
    assert!(gone.contains(&error.error.kind()), "{error}");
    let _ = std::fs::remove_dir_all(&scratch);
}

/// A built host, as `just dev` builds it beside oso, starts `cat` and moves a line both ways.
/// Run by hand, with `OSO_SESSION_HOST_TEST_BINARY` naming the host and `XDG_RUNTIME_DIR` a
/// scratch directory, as the host binds its socket there.
#[test]
#[ignore = "needs a built host and a scratch XDG_RUNTIME_DIR"]
fn a_built_host_runs_claude() {
    let host = std::env::var_os("OSO_SESSION_HOST_TEST_BINARY").expect("the host's path");
    let host = Executable::absolute(host).unwrap();
    let scratch = scratch();
    let cat = Executable::absolute("/bin/cat").unwrap();
    let connected = connect(&host, &start_for(&cat, &scratch)).unwrap();
    let outs = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&outs);
    let stream = Stream::through(
        Lines::Claude,
        connected,
        None,
        Box::new(move |out| into.lock().unwrap().push(out)),
    )
    .unwrap();
    // `cat` writes `initialize` back, which reads as an event.
    assert!(eventually(|| events(&outs) > 0), "nothing came back");
    stream.stop();
    let ended = || matches!(outs.lock().unwrap().last(), Some(Out::Ended { .. }));
    assert!(eventually(ended), "no end");
    let _ = std::fs::remove_dir_all(&scratch);
}
