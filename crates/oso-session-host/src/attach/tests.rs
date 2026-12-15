//! oso's side of an attach, and of a look, against a host played in this test: this process
//! listens as a host in a scratch private directory and answers as the test says. On macOS the host is this test
//! binary, proven as an ad hoc build's.
//!
//! Must not depend on: the person's own private directory: every path is a scratch one,
//! removed at the end.

use std::os::unix::fs::DirBuilderExt as _;
use std::path::{Path, PathBuf};

use oso_platform::control::{ControlDir, Socket};

use super::{NotAttached, attach_in, look_in};
use crate::wire::{Attach, StateDir, VERSIONS};
// What only a host this test proves needs: a played host answers on macOS alone, where a peer
// is proven.
#[cfg(target_os = "macos")]
use crate::wire::{Claude, FromHost, Hello, Looked, Refusal, ToHost, read_frame, write_frame};

/// A scratch directory of its own, short enough for a socket path under it, removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = (0..)
            .map(|n| std::env::temp_dir().join(format!("osa-{}-{n}", std::process::id())))
            .find(|path| std::fs::DirBuilder::new().mode(0o700).create(path).is_ok())
            .unwrap();
        Self(path)
    }

    fn dir(&self) -> ControlDir {
        ControlDir::at(self.0.join("c")).unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const STATE_DIR: StateDir = StateDir {
    device: 1,
    inode: 2,
};

fn attach() -> Attach {
    Attach {
        versions: VERSIONS,
        state_dir: STATE_DIR,
    }
}

#[cfg(target_os = "macos")]
fn hello() -> Hello {
    Hello {
        versions: VERSIONS,
        session: "session-1".to_owned(),
        claude: Claude::Running {
            pid: 4300,
            started_ns: 7,
        },
        blob: b"blob".to_vec(),
        floor: 3,
        pins: vec![1, 2],
        orphaned_ms: 1500,
    }
}

fn this() -> PathBuf {
    std::env::current_exe().unwrap()
}

/// Plays a host in `dir` that takes one connection, checks oso's hello, and answers `answer`.
#[cfg(target_os = "macos")]
fn host(dir: &ControlDir, answer: Vec<u8>) -> std::thread::JoinHandle<()> {
    host_hearing(dir, ToHost::Hello(attach()), answer)
}

/// Plays a host in `dir` that takes one connection, checks that its first frame is `first`,
/// and answers `answer`.
#[cfg(target_os = "macos")]
fn host_hearing(dir: &ControlDir, first: ToHost, answer: Vec<u8>) -> std::thread::JoinHandle<()> {
    let listener = dir.listen(Socket::Host).unwrap();
    std::thread::spawn(move || {
        let mut stream = listener.accept().unwrap();
        let body = read_frame(&mut stream).unwrap().unwrap();
        assert_eq!(ToHost::from_body(&body).unwrap(), first);
        write_frame(&mut stream, &answer).unwrap();
    })
}

#[cfg(target_os = "macos")]
fn looked() -> Looked {
    Looked {
        versions: VERSIONS,
        session: "session-1".to_owned(),
        state_dir: STATE_DIR,
        oso: b"/o".to_vec(),
        claude: Claude::Running {
            pid: 4300,
            started_ns: 7,
        },
        owner: Some(4200),
        orphaned_ms: 0,
    }
}

/// A look says the versions it is given, and reads what the host is, a refusal, or a host of
/// version 1's answer, which refuses it as malformed.
#[cfg(target_os = "macos")]
#[test]
fn a_look_reads_what_the_host_is_or_why_not() {
    let look = |versions| ToHost::Look { versions };
    let scratch = Scratch::new();
    let dir = scratch.dir();
    let host = host_hearing(&dir, look(VERSIONS), FromHost::Looked(looked()).to_bytes());
    let seen = look_in(&dir, std::process::id(), VERSIONS, &this()).unwrap();
    assert_eq!(seen, looked());
    host.join().unwrap();

    for (versions, answer, said) in [
        ((0, 0), Refusal::Version, "a refusal"),
        (VERSIONS, Refusal::Malformed, "a host of version 1"),
    ] {
        let scratch = Scratch::new();
        let dir = scratch.dir();
        let host = host_hearing(&dir, look(versions), FromHost::Refused(answer).to_bytes());
        let refused = look_in(&dir, std::process::id(), versions, &this());
        assert!(
            matches!(refused, Err(NotAttached::Refused(why)) if why == answer),
            "{said}"
        );
        host.join().unwrap();
    }

    // A hello is no answer to a look.
    let scratch = Scratch::new();
    let dir = scratch.dir();
    let host = host_hearing(&dir, look(VERSIONS), FromHost::Hello(hello()).to_bytes());
    let not = look_in(&dir, std::process::id(), VERSIONS, &this());
    assert!(matches!(not, Err(NotAttached::Malformed)));
    host.join().unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn a_proven_host_is_attached_with_its_hello() {
    let scratch = Scratch::new();
    let dir = scratch.dir();
    let host = host(&dir, FromHost::Hello(hello()).to_bytes());
    let attached = attach_in(&dir, std::process::id(), attach(), &this()).unwrap();
    assert_eq!(attached.pid, std::process::id());
    assert_eq!(attached.hello, hello());
    host.join().unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn a_refusal_and_what_is_not_a_hello_are_said() {
    let scratch = Scratch::new();
    let dir = scratch.dir();
    let host = self::host(&dir, FromHost::Refused(Refusal::Busy).to_bytes());
    let refused = attach_in(&dir, std::process::id(), attach(), &this());
    assert!(matches!(refused, Err(NotAttached::Refused(Refusal::Busy))));
    host.join().unwrap();

    let scratch = Scratch::new();
    let dir = scratch.dir();
    let host = self::host(&dir, b"not a frame of the host's".to_vec());
    let malformed = attach_in(&dir, std::process::id(), attach(), &this());
    assert!(matches!(malformed, Err(NotAttached::Malformed)));
    host.join().unwrap();
}

/// A host that runs another program, or a process listening under another's name, is not
/// attached, and is told nothing.
#[test]
fn a_host_not_proven_is_told_nothing() {
    let scratch = Scratch::new();
    let dir = scratch.dir();
    let _listener = dir.listen(Socket::Host).unwrap();
    let other = attach_in(&dir, std::process::id(), attach(), Path::new("/bin/ls"));
    assert!(matches!(other, Err(NotAttached::Unproven)));

    // This process's socket, under process 1's name.
    let ours = dir.path().join(format!("{}-host.sock", std::process::id()));
    std::os::unix::fs::symlink(ours, dir.path().join("1-host.sock")).unwrap();
    let squatted = attach_in(&dir, 1, attach(), &this());
    assert!(matches!(squatted, Err(NotAttached::Unproven)));
    // A look is proven the same way.
    let looked = look_in(&dir, 1, VERSIONS, &this());
    assert!(matches!(looked, Err(NotAttached::Unproven)));
}

#[test]
fn a_host_gone_is_unreachable() {
    let scratch = Scratch::new();
    let dir = scratch.dir();
    let listener = dir.listen(Socket::Host).unwrap();
    drop(listener);
    let gone = attach_in(&dir, std::process::id(), attach(), &this());
    assert!(matches!(gone, Err(NotAttached::Unreachable(_))));
    let none = attach_in(&dir, 8, attach(), &this());
    assert!(matches!(none, Err(NotAttached::Unreachable(_))));
}
