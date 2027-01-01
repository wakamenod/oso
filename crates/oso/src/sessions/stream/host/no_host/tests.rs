//! The reason each way a host does not start its session is given, by stand-in hosts.
//!
//! Must not depend on: a built host, the person's state or how fast the machine is: a stand-in
//! that is late never answers at all, and one that is slow has far longer than it takes.

use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use oso_platform::process::Executable;
use oso_session_host::wire::{Claude, End, FromHost, Hello, Refusal, VERSIONS};

use super::super::tests::{scratch, start_for};
use super::super::{ClaudeStart, HELLO_WAIT, connect, connect_within};
use super::{Failed, NoHost, Until};
use crate::loopback::script;

/// A scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn failed(host: &Path, state_dir: &Path) -> Failed {
    let cat = Executable::absolute("/bin/cat").unwrap();
    let host = Executable::absolute(host).unwrap();
    connect(&host, &start_for(&cat, state_dir)).unwrap_err()
}

/// Why a stand-in host that runs `lines` starts nothing. It may write `answer`, in the file
/// `$answer`, to its connection.
fn why(lines: &str, answer: &[u8]) -> NoHost {
    let scratch = Scratch(scratch());
    let (host, bytes) = (scratch.0.join("host"), scratch.0.join("answer"));
    std::fs::write(&bytes, answer).unwrap();
    let answer = bytes.display();
    script::write_linked(&host, &format!("#!/bin/sh\nanswer='{answer}'\n{lines}\n"));
    failed(&host, &scratch.0).why
}

/// How long a host that never answers is waited for here.
const SHORT: Duration = Duration::from_millis(200);

/// [`why`], for a host that never answers.
fn why_late(lines: &str, start: usize) -> NoHost {
    let scratch = Scratch(scratch());
    let host = scratch.0.join("host");
    script::write_linked(&host, &format!("#!/bin/sh\n{lines}\n"));
    let cat = Executable::absolute("/bin/cat").unwrap();
    let host = Executable::absolute(&host).unwrap();
    let args = [OsString::from("x".repeat(start))];
    let claude = ClaudeStart {
        args: &args,
        ..start_for(&cat, &scratch.0)
    };
    connect_within(&host, &claude, SHORT).unwrap_err().why
}

/// More bytes than a connection holds unread, so that a start this large waits for its host.
const LARGE: usize = 2 << 20;

/// Answers, then stays until it is told to end, so that its answer is what counts.
const ANSWERS: &str = "cat \"$answer\" >&3\nexec sleep 60";

#[test]
fn a_host_that_ends_says_why_by_its_status() {
    assert_eq!(why("exit 3", b""), NoHost::NoSandbox);
    assert_eq!(why("exit 5", b""), NoHost::NotStarted);
    assert_eq!(why("exit 8", b""), NoHost::NoSignature);
    // As macOS ends a program whose signature it refuses.
    assert_eq!(why("kill -9 $$", b""), NoHost::Killed);
    for other in ["exit 0", "exit 4", "kill -15 $$"] {
        assert_eq!(why(other, b""), NoHost::Gone, "{other}");
    }
}

#[test]
fn a_host_that_says_nothing_is_late() {
    // The hello is waited for, and the start's write, which a host that hangs never reads.
    assert_eq!(why_late("exec sleep 60", 0), NoHost::Late);
    assert_eq!(why_late("exec sleep 60", LARGE), NoHost::Late);
}

/// The start's write and the hello have one limit together, however many calls they take: past it,
/// a write that would be taken and a read of what is there are both late.
#[test]
fn nothing_is_read_or_written_past_the_limit() {
    let (mut ours, mut theirs) = ControlStream::pair().unwrap();
    theirs.write_all(b"hello").unwrap();
    let mut past = Until::new(&mut ours, Instant::now());
    assert_eq!(past.write(b"x").unwrap_err().kind(), ErrorKind::TimedOut);
    let mut buf = [0; 5];
    assert_eq!(past.read(&mut buf).unwrap_err().kind(), ErrorKind::TimedOut);
    let mut ahead = Until::new(&mut ours, Instant::now() + HELLO_WAIT);
    assert_eq!(ahead.write(b"x").unwrap(), 1);
    ahead.read_exact(&mut buf).unwrap();
    assert_eq!(&buf, b"hello");
}

/// A host is waited for longer than `QUIET_PEER`, as macOS may hold a new file's first start for
/// that long: before it takes the start, and before it answers. It refuses here, so that no
/// process is left; a host given up says nothing.
#[test]
fn a_host_slower_than_a_quiet_peer_is_heard() {
    use oso_session_host::limits::QUIET_PEER;
    let refused = FromHost::Refused(Refusal::Version).to_bytes();
    let slow = QUIET_PEER + Duration::from_secs(1);
    assert!(slow * 3 < HELLO_WAIT, "room for a busy machine");
    let slow = format!("sleep {}\n{ANSWERS}", slow.as_secs());
    assert_eq!(why(&slow, &refused), NoHost::Refused);
}

/// The same while the start's write waits for the host to read.
#[test]
fn a_host_slow_to_read_its_start_is_heard() {
    use oso_session_host::limits::QUIET_PEER;
    let scratch = Scratch(scratch());
    let (host, answer) = (scratch.0.join("host"), scratch.0.join("answer"));
    std::fs::write(&answer, FromHost::Refused(Refusal::Version).to_bytes()).unwrap();
    let slow = (QUIET_PEER + Duration::from_secs(1)).as_secs();
    // Its copy of the connection ends with oso's.
    let lines = format!(
        "sleep {slow}\ncat <&3 >/dev/null &\ncat '{}' >&3\nexec sleep 60",
        answer.display()
    );
    script::write_linked(&host, &format!("#!/bin/sh\n{lines}\n"));
    let cat = Executable::absolute("/bin/cat").unwrap();
    let args = [OsString::from("x".repeat(LARGE))];
    let claude = ClaudeStart {
        args: &args,
        ..start_for(&cat, &scratch.0)
    };
    let host = Executable::absolute(&host).unwrap();
    assert_eq!(connect(&host, &claude).unwrap_err().why, NoHost::Refused);
}

#[test]
fn a_host_that_answers_otherwise_is_told_apart() {
    let refused = FromHost::Refused(Refusal::Version).to_bytes();
    assert_eq!(why(ANSWERS, &refused), NoHost::Refused);
    let ended = FromHost::Hello(Hello {
        versions: VERSIONS,
        session: "s".to_owned(),
        claude: Claude::Ended(End::Code(1)),
        blob: Vec::new(),
        floor: 0,
        pins: Vec::new(),
        orphaned_ms: 0,
    });
    assert_eq!(why(ANSWERS, &ended.to_bytes()), NoHost::Ended);
    // A frame of one byte that is no tag.
    assert_eq!(why(ANSWERS, &[1, 0, 0, 0, 255]), NoHost::Unknown);
}

/// A file with the right to run that the system starts as no program.
#[test]
fn a_host_the_system_does_not_start_is_told_apart() {
    use std::os::unix::fs::PermissionsExt as _;
    let scratch = Scratch(scratch());
    let host = scratch.0.join("host");
    std::fs::write(&host, [0_u8; 64]).unwrap();
    std::fs::set_permissions(&host, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(failed(&host, &scratch.0).why, NoHost::NotSpawned);
}

/// The state directory a host is told is gone.
#[test]
fn a_start_oso_cannot_prepare_is_told_apart() {
    let scratch = Scratch(scratch());
    let gone = scratch.0.join("gone");
    assert_eq!(
        failed(Path::new("/usr/bin/true"), &gone).why,
        NoHost::NotPrepared
    );
}
