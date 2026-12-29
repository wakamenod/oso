//! The reason each way a host does not start its session is given, by stand-in hosts.
//!
//! Must not depend on: a built host, the person's state or how fast the machine is: a stand-in
//! that is late never answers at all.

use std::path::{Path, PathBuf};

use oso_platform::process::Executable;
use oso_session_host::wire::{Claude, End, FromHost, Hello, Refusal, VERSIONS};

use super::super::connect;
use super::super::tests::{scratch, start_for};
use super::{Failed, NoHost};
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
    script::write(&host, &format!("#!/bin/sh\nanswer='{answer}'\n{lines}\n"));
    failed(&host, &scratch.0).why
}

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
    assert_eq!(why("exec sleep 60", b""), NoHost::Late);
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
