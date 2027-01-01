//! A host run as oso runs it: this test binary, started again in a host's role with one end of
//! a pair as descriptor 3, its private directory a scratch one, and `cat` standing in for
//! `claude`. The test speaks oso's side of the wire. On macOS the host is in its sandbox, and a
//! later peer is this test binary, proven as an ad hoc build's.
//!
//! Must not depend on: the person's own private directory or state: every path is a scratch
//! one, removed at the end.

#[cfg(target_os = "macos")]
use std::io::Read as _;
use std::os::fd::AsFd as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use oso_platform::control::ControlStream;
use oso_platform::process::{Child, Executable, PassedFd, Sink, Source, Spawn, spawn};

use crate::wire::{
    Attach, Claude, End, FromHost, Hello, Kind, Line, Spec, StateDir, ToHost, VERSIONS, read_frame,
    write_frame,
};

mod look;

/// Set in the host this test starts, to its role.
const ROLE: &str = "OSO_SESSION_HOST_TEST_ROLE";
/// Set in a host to make its orphan timeout so many milliseconds.
pub(super) const ORPHAN_MS: &str = "OSO_SESSION_HOST_TEST_ORPHAN_MS";
/// `SIGTERM`'s number, on macOS and Linux alike.
const SIGTERM: i32 = 15;
/// How long a test waits for a frame or an exit.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the host this test starts runs. Nothing without [`ROLE`].
#[test]
#[ignore = "run only as the host the other tests start"]
fn session_host_role() {
    if std::env::var(ROLE).as_deref() == Ok("host") {
        std::process::exit(i32::from(super::run()));
    }
}

/// The tests that start a host, in a copy of this binary in a folder that holds nothing else. macOS
/// lists the whole folder of a program each time its signature is read, and cargo's folder grows by
/// thousands of files a day, until a proof takes longer than a host waits. A copy, as an ad hoc build
/// is judged by its path, and a hard link has two; and one for all, as macOS checks each new program
/// at its first start.
#[cfg(target_os = "macos")]
#[test]
fn the_tests_with_a_host_pass_from_a_small_folder() {
    /// Removed at the end, also of a red test.
    struct Folder(PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let folder = Folder(scratch());
    let program = folder.0.join("osh");
    std::fs::copy(this(), &program).unwrap();
    let mut tests = spawn(&Spawn {
        executable: &Executable::absolute(&program).unwrap(),
        args: &[
            "serve::tests::".into(),
            "--ignored".into(),
            "--skip".into(),
            "session_host_role".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Inherit,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let mut said = String::new();
    let mut stdout = tests.stdout.take().unwrap();
    stdout.read_to_string(&mut said).unwrap();
    assert!(tests.wait().unwrap().success(), "{said}");
    assert!(!said.contains("running 0 tests"), "{said}");
}

/// A host started for one test, with its scratch directory, and the first owner's connection.
struct Started {
    host: Child,
    owner: ControlStream,
    scratch: PathBuf,
    state_dir: StateDir,
}

impl Drop for Started {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
        let _ = std::fs::remove_dir_all(&self.scratch);
    }
}

fn this() -> PathBuf {
    std::env::current_exe().unwrap()
}

/// A scratch directory of its own, short enough for a socket path under it: the first name
/// not taken, made at once, so tests running together never share one.
fn scratch() -> PathBuf {
    (0..)
        .map(|n| std::env::temp_dir().join(format!("osh-{}-{n}", std::process::id())))
        .find(|path| std::fs::DirBuilder::new().mode(0o700).create(path).is_ok())
        .unwrap()
}

/// Starts a host with `program` and `args` as its `claude`, `more` set in its environment,
/// and sends it its start.
fn start_with(program: &str, args: &[&str], more: &[(&str, &str)]) -> Started {
    start_from(&this(), program, args, more)
}

/// [`start_with`], the host run from `file`, this test binary or a copy of it.
fn start_from(
    file: &std::path::Path,
    program: &str,
    args: &[&str],
    more: &[(&str, &str)],
) -> Started {
    let scratch = scratch();
    let meta = std::fs::metadata(&scratch).unwrap();
    let state_dir = StateDir {
        device: meta.dev(),
        inode: meta.ino(),
    };
    let (mut owner, theirs) = ControlStream::pair().unwrap();
    let test = Executable::absolute(file).unwrap();
    let mut set = vec![(ROLE, std::ffi::OsStr::new("host"))];
    set.push(("XDG_RUNTIME_DIR", scratch.as_os_str()));
    for (name, value) in more {
        set.push((name, std::ffi::OsStr::new(value)));
    }
    let host = spawn(&Spawn {
        executable: &test,
        args: &[
            "serve::tests::session_host_role".into(),
            "--exact".into(),
            "--ignored".into(),
            "--test-threads=1".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Inherit,
        own_process_group: false,
        own_session: false,
        set: &set,
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })
    .unwrap();
    drop(theirs);
    owner.set_read_timeout(Some(PATIENCE)).unwrap();
    send(
        &mut owner,
        &ToHost::Start(Spec {
            versions: VERSIONS,
            program: program.as_bytes().to_vec(),
            args: args.iter().map(|arg| arg.as_bytes().to_vec()).collect(),
            env: Vec::new(),
            cwd: b"/".to_vec(),
            session: "session-1".to_owned(),
            oso: this().as_os_str().as_bytes().to_vec(),
            state_dir,
            blob: b"blob".to_vec(),
        }),
    );
    Started {
        host,
        owner,
        scratch,
        state_dir,
    }
}

fn start_cat() -> Started {
    start_with("/bin/cat", &[], &[])
}

fn send(stream: &mut ControlStream, frame: &ToHost) {
    write_frame(stream, &frame.to_bytes()).unwrap();
}

fn recv(stream: &mut ControlStream) -> Option<FromHost> {
    let body = read_frame(stream).ok()??;
    Some(FromHost::from_body(&body).unwrap())
}

fn hello(stream: &mut ControlStream) -> Hello {
    match recv(stream) {
        Some(FromHost::Hello(hello)) => hello,
        other => panic!("not a hello: {other:?}"),
    }
}

fn line(stream: &mut ControlStream) -> Line {
    match recv(stream) {
        Some(FromHost::Line(line)) => line,
        other => panic!("not a line: {other:?}"),
    }
}

/// The next `n` lines, in the order they came.
fn lines(stream: &mut ControlStream, n: usize) -> Vec<Line> {
    (0..n).map(|_| line(stream)).collect()
}

/// Waits for `child` to end, within the patience; its status.
fn exits(child: &mut Child) -> std::process::ExitStatus {
    let deadline = Instant::now() + PATIENCE;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < deadline, "the host never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A line written and its echo, whichever came first, by kind.
fn written_and_echoed(lines: &[Line], text: &[u8]) -> bool {
    let has = |kind| {
        lines
            .iter()
            .any(|line| line.kind == kind && line.bytes == text)
    };
    has(Kind::In) && has(Kind::Out)
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"
)]
fn a_host_starts_claude_and_moves_whole_lines_both_ways() {
    let mut started = start_cat();
    let first = hello(&mut started.owner);
    assert_eq!(first.versions, VERSIONS);
    assert_eq!(first.session, "session-1");
    assert_eq!(first.blob, b"blob");
    assert_eq!(first.orphaned_ms, 0);
    assert!(matches!(first.claude, Claude::Running { pid, .. } if pid > 0));
    send(&mut started.owner, &ToHost::Input(b"{\"a\":1}".to_vec()));
    let got = lines(&mut started.owner, 2);
    assert!(written_and_echoed(&got, b"{\"a\":1}"), "{got:?}");
    let mut seqs: Vec<u64> = got.iter().map(|line| line.seq).collect();
    seqs.sort_unstable();
    assert_eq!(seqs, [1, 2], "one count");
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"
)]
fn a_stop_ends_claude_and_the_host_ends_once_the_end_is_acked() {
    // Not `cat`: a stop closes the input before its `SIGTERM`, and `cat` may end by that first.
    let mut started = start_with("/bin/sleep", &["60"], &[]);
    hello(&mut started.owner);
    send(&mut started.owner, &ToHost::Stop);
    let end = line(&mut started.owner);
    assert_eq!(end.kind, Kind::End(End::Signal(SIGTERM)));
    // Not before the ack.
    std::thread::sleep(Duration::from_millis(200));
    assert!(started.host.try_wait().unwrap().is_none());
    send(&mut started.owner, &ToHost::Ack(end.seq));
    assert!(exits(&mut started.host).success());
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"
)]
fn claude_ending_by_itself_is_logged_with_its_code() {
    let mut started = start_with("/bin/sh", &["-c", "echo out; echo err >&2; exit 3"], &[]);
    hello(&mut started.owner);
    let mut got = Vec::new();
    while !got
        .iter()
        .any(|line: &Line| matches!(line.kind, Kind::End(_)))
    {
        got.push(line(&mut started.owner));
    }
    let kinds: Vec<Kind> = got.iter().map(|line| line.kind).collect();
    assert!(
        kinds.contains(&Kind::Out) && kinds.contains(&Kind::Err),
        "{got:?}"
    );
    assert_eq!(got.last().unwrap().kind, Kind::End(End::Code(3)));
    send(&mut started.owner, &ToHost::Ack(got.last().unwrap().seq));
    assert!(exits(&mut started.host).success());
}

#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"
)]
fn an_orphaned_host_ends_claude_after_its_timeout_and_exits() {
    let mut started = start_with("/bin/cat", &[], &[(ORPHAN_MS, "300")]);
    hello(&mut started.owner);
    started.owner.shutdown();
    assert!(exits(&mut started.host).success());
}

/// A host started in `scratch` with no start sent yet, and the first owner's end.
fn spawn_unstarted(scratch: &std::path::Path) -> (Child, ControlStream) {
    let (owner, theirs) = ControlStream::pair().unwrap();
    let test = Executable::absolute(this()).unwrap();
    let host = spawn(&Spawn {
        executable: &test,
        args: &[
            "serve::tests::session_host_role".into(),
            "--exact".into(),
            "--ignored".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Inherit,
        own_process_group: false,
        own_session: false,
        set: &[
            (ROLE, std::ffi::OsStr::new("host")),
            ("XDG_RUNTIME_DIR", scratch.as_os_str()),
        ],
        terminal: None,
        pass_fd: Some(PassedFd::new(theirs.as_fd())),
        args_logged: true,
    })
    .unwrap();
    drop(theirs);
    owner.set_read_timeout(Some(PATIENCE)).unwrap();
    (host, owner)
}

/// The test binary, signed ad hoc as every local build is, reads its own signature: a host
/// built here starts (ADR 0312, P2's certificate half).
#[test]
fn a_local_build_reads_its_own_signature() {
    assert!(crate::proof::own().is_some());
}

#[test]
fn a_start_that_is_not_one_is_refused() {
    let scratch = scratch();
    let (mut host, mut owner) = spawn_unstarted(&scratch);
    send(&mut owner, &ToHost::Ack(1));
    assert_eq!(
        recv(&mut owner),
        Some(FromHost::Refused(crate::wire::Refusal::Malformed))
    );
    assert_eq!(exits(&mut host).code(), Some(4));
    let _ = std::fs::remove_dir_all(&scratch);
}

/// A start in versions the host does not share is refused before it spawns anything, and
/// before it reads what follows them (ADR 0312, step 3, question 4).
#[test]
fn a_start_in_other_versions_is_refused_before_anything_runs() {
    let scratch = scratch();
    let spawned = scratch.join("spawned");
    let later = (VERSIONS.1 + 1, VERSIONS.1 + 2);
    let (mut host, mut owner) = spawn_unstarted(&scratch);
    send(
        &mut owner,
        &ToHost::Start(Spec {
            versions: later,
            program: b"/usr/bin/touch".to_vec(),
            args: vec![spawned.as_os_str().as_bytes().to_vec()],
            env: Vec::new(),
            cwd: b"/".to_vec(),
            session: "session-1".to_owned(),
            oso: this().as_os_str().as_bytes().to_vec(),
            state_dir: StateDir {
                device: 0,
                inode: 0,
            },
            blob: Vec::new(),
        }),
    );
    assert_eq!(
        recv(&mut owner),
        Some(FromHost::Refused(crate::wire::Refusal::Version))
    );
    assert_eq!(exits(&mut host).code(), Some(7));
    assert!(!spawned.exists(), "nothing ran");

    // A later version's start reads as this one's could not: the versions still say.
    let (mut host, mut owner) = spawn_unstarted(&scratch);
    let mut frame = Vec::new();
    let body = [
        [1].as_slice(),
        &later.0.to_le_bytes(),
        &later.1.to_le_bytes(),
        &[0xff; 7],
    ]
    .concat();
    frame.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
    frame.extend_from_slice(&body);
    write_frame(&mut owner, &frame).unwrap();
    assert_eq!(
        recv(&mut owner),
        Some(FromHost::Refused(crate::wire::Refusal::Version))
    );
    assert_eq!(exits(&mut host).code(), Some(7));
    let _ = std::fs::remove_dir_all(&scratch);
}

/// The host's socket, in its scratch private directory.
fn connect(started: &Started) -> ControlStream {
    use oso_platform::control::{ControlDir, Socket};
    let dir = ControlDir::at(started.scratch.join("oso")).unwrap();
    let (_, stream) = dir.connect(Socket::Host, Some(started.host.id())).unwrap();
    stream.set_read_timeout(Some(PATIENCE)).unwrap();
    stream
}

fn attach_hello(state_dir: StateDir) -> ToHost {
    ToHost::Hello(Attach {
        versions: VERSIONS,
        state_dir,
    })
}

/// A detached host keeps its lines, and the next owner gets the hello and every line kept.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"]
fn a_new_owner_gets_what_the_last_one_left() {
    let mut started = start_cat();
    hello(&mut started.owner);
    send(&mut started.owner, &ToHost::Input(b"one".to_vec()));
    let first = lines(&mut started.owner, 2);
    assert!(written_and_echoed(&first, b"one"), "{first:?}");
    send(&mut started.owner, &ToHost::Pin(1));
    send(&mut started.owner, &ToHost::Blob(b"later".to_vec()));
    send(&mut started.owner, &ToHost::Detach);
    // The detach is taken before the hello is heard: frames are applied in order.
    assert_eq!(recv(&mut started.owner), None);
    let mut next = connect(&started);
    send(&mut next, &attach_hello(started.state_dir));
    let again = hello(&mut next);
    assert_eq!(again.blob, b"later");
    assert_eq!(again.pins, [1]);
    let replayed = lines(&mut next, 2);
    assert_eq!(
        replayed.iter().map(|line| line.seq).collect::<Vec<_>>(),
        [1, 2]
    );
    assert!(written_and_echoed(&replayed, b"one"));
    // The new owner drives it as the first did.
    send(&mut next, &ToHost::Input(b"two".to_vec()));
    assert!(written_and_echoed(&lines(&mut next, 2), b"two"));
}

/// oso's own attach (step 4) takes a real host its first owner left: the host proven, its hello
/// read, and its replay next on the connection.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"]
fn oso_attaches_a_host_its_first_owner_left() {
    use crate::attach::attach_in;
    use crate::wire::Attach;
    use oso_platform::control::ControlDir;
    let mut started = start_cat();
    hello(&mut started.owner);
    send(&mut started.owner, &ToHost::Input(b"one".to_vec()));
    assert!(written_and_echoed(&lines(&mut started.owner, 2), b"one"));
    send(&mut started.owner, &ToHost::Blob(b"blob".to_vec()));
    send(&mut started.owner, &ToHost::Detach);
    assert_eq!(recv(&mut started.owner), None);
    let dir = ControlDir::at(started.scratch.join("oso")).unwrap();
    let attach = Attach {
        versions: VERSIONS,
        state_dir: started.state_dir,
    };
    let mut attached = attach_in(&dir, started.host.id(), attach, &this()).unwrap();
    assert_eq!(attached.pid, started.host.id());
    assert_eq!(attached.hello.session, "session-1");
    assert_eq!(attached.hello.blob, b"blob");
    attached
        .connection
        .set_read_timeout(Some(PATIENCE))
        .unwrap();
    assert!(written_and_echoed(
        &lines(&mut attached.connection, 2),
        b"one"
    ));
}

/// On Linux no peer is proven yet (ADR 0312, step 8): one that would be busy on macOS is
/// unverified there.
#[test]
#[cfg_attr(
    target_os = "macos",
    ignore = "run in a copy, by the_tests_with_a_host_pass_from_a_small_folder"
)]
fn a_second_peer_another_state_directory_and_another_version_are_refused() {
    use crate::wire::Refusal;
    let mut started = start_cat();
    hello(&mut started.owner);
    let mut busy = connect(&started);
    send(&mut busy, &attach_hello(started.state_dir));
    let second = if cfg!(target_os = "macos") {
        Refusal::Busy
    } else {
        Refusal::Unverified
    };
    assert_eq!(recv(&mut busy), Some(FromHost::Refused(second)));
    let mut other = connect(&started);
    send(
        &mut other,
        &attach_hello(StateDir {
            device: started.state_dir.device,
            inode: started.state_dir.inode + 1,
        }),
    );
    assert_eq!(recv(&mut other), Some(FromHost::Refused(Refusal::StateDir)));
    let mut newer = connect(&started);
    send(
        &mut newer,
        &ToHost::Hello(Attach {
            versions: (VERSIONS.1 + 1, VERSIONS.1 + 2),
            state_dir: started.state_dir,
        }),
    );
    assert_eq!(recv(&mut newer), Some(FromHost::Refused(Refusal::Version)));
    let mut silent = connect(&started);
    send(&mut silent, &ToHost::Ack(1));
    assert_eq!(
        recv(&mut silent),
        Some(FromHost::Refused(Refusal::Malformed))
    );
    // The owner is still the owner.
    send(&mut started.owner, &ToHost::Input(b"still".to_vec()));
    assert!(written_and_echoed(&lines(&mut started.owner, 2), b"still"));
}
