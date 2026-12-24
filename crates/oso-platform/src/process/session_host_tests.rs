//! A session's host's sandbox from the inside (ADR 0312, step 1): a child of this test starts
//! its children, enters [`Profile::SessionHost`] and then must still judge the code at the
//! other end of its socket and stop its children, the grandchild of a process group too, while
//! writing a file and starting a process fail. In a child, as entering cannot be undone; every
//! process here runs this test binary, in one of the roles below. The socket is one end of a
//! pair, made through `libc` and passed as descriptor 3, as only `control` holds the standard
//! library's sockets, and `control` may not spawn; taking a connection inside the sandbox was
//! measured in ADR 0312's P2.
//!
//! Must not depend on: `control`.

use std::ffi::OsStr;
use std::io::{BufRead as _, BufReader};
use std::os::fd::{AsFd as _, BorrowedFd, FromRawFd as _, OwnedFd};
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::process::{Child, Executable, PassedFd, Signal, Sink, Source, Spawn, spawn, start_time};
use crate::sandbox::{Profile, enter};
use crate::signature::{check_peer_signed_like_this_app, own_signer};

/// Set in each process this test starts: `host`, `leader` or `sleeper`.
const ROLE: &str = "OSO_SESSION_HOST_TEST_ROLE";
/// The descriptor the host gets its end of the pair as.
const PASSED_FD: i32 = 3;
/// What the host prints once all went as measured in ADR 0312's P0.
const PASSED: &str = "session host: as measured";
/// How long a check waits for a process to end.
const PATIENCE: Duration = Duration::from_secs(10);

/// Starts a host in its sandbox, with a socket to this process, and reads what it found.
#[test]
fn a_sandboxed_host_judges_its_peer_and_stops_its_children_but_writes_and_starts_nothing() {
    let (ours, theirs) = pair();
    let host = start(
        "host",
        false,
        Sink::Piped,
        Some(PassedFd::new(theirs.as_fd())),
    )
    .unwrap();
    drop(theirs);
    let out = host.wait_with_output().unwrap();
    drop(ours);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    // A grandchild the signal missed is ended here, outside the sandbox, so none is left.
    if let Some(pid) = grandchild(&text)
        && gone(pid, Duration::ZERO).is_none()
    {
        // SAFETY: `kill` takes plain integers; `pid` runs this test binary, as checked.
        unsafe { libc::kill(libc::pid_t::try_from(pid).unwrap(), libc::SIGKILL) };
    }
    assert!(out.status.success() && text.contains(PASSED), "{text}");
}

/// What the processes this test starts run, by [`ROLE`]. Nothing without it.
#[test]
#[ignore = "run only by a_sandboxed_host_judges_its_peer_and_stops_its_children_but_writes_and_starts_nothing"]
fn session_host_role() {
    match std::env::var(ROLE).as_deref() {
        Ok("host") => host(),
        Ok("leader") => leader(),
        Ok("sleeper") => std::thread::sleep(PATIENCE * 6),
        _ => {}
    }
}

/// The host: starts a child and a group with a grandchild, enters its sandbox, and checks what
/// it can still do.
fn host() {
    // SAFETY: the test passed its end of the pair as descriptor 3, open for this process's
    // life; it is only borrowed here.
    let socket = unsafe { BorrowedFd::borrow_raw(PASSED_FD) };
    let mut child = start("sleeper", false, Sink::Null, None).unwrap();
    let mut leader = start("leader", true, Sink::Piped, None).unwrap();
    // The test harness writes lines of its own first.
    let grandchild = BufReader::new(leader.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .find_map(|line| grandchild(&line))
        .unwrap();
    say(&format!("grandchild {grandchild}"));
    let written = std::env::temp_dir().join(format!("osoh-{}", std::process::id()));

    enter(Profile::SessionHost).unwrap();

    assert!(
        std::fs::write(&written, b"x").is_err(),
        "a file was written"
    );
    assert!(
        start("sleeper", false, Sink::Null, None).is_err(),
        "a process started"
    );
    assert_eq!(
        check_peer_signed_like_this_app(socket, &this(), own_signer().unwrap()),
        Ok(()),
        "the peer's code was judged"
    );
    child.terminate().unwrap();
    assert!(!child.wait().unwrap().success(), "the child was stopped");
    leader.signal_group(Signal::Terminate).unwrap();
    assert!(!leader.wait().unwrap().success(), "the leader was stopped");
    assert!(
        gone(grandchild, PATIENCE).is_some(),
        "the group's signal reached the grandchild"
    );
    say(PASSED);
}

/// A group's leader: starts a sleeper in its group, says its ID and waits for it.
fn leader() {
    let mut sleeper = start("sleeper", false, Sink::Null, None).unwrap();
    say(&format!("grandchild {}", sleeper.id()));
    let _ = sleeper.wait();
}

/// This test binary, started in `role`; in a process group of its own if `group`.
fn start(
    role: &str,
    group: bool,
    stdout: Sink,
    pass_fd: Option<PassedFd<'_>>,
) -> std::io::Result<Child> {
    let test = Executable::absolute(this())?;
    spawn(&Spawn {
        executable: &test,
        args: &[
            "process::session_host_tests::session_host_role".into(),
            "--exact".into(),
            "--ignored".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout,
        stderr: Sink::Piped,
        own_process_group: group,
        own_session: false,
        set: &[(ROLE, OsStr::new(role))],
        terminal: None,
        pass_fd,
        args_logged: true,
    })
}

/// Writes `line` to the standard output at once, for the process that reads it.
fn say(line: &str) {
    use std::io::Write as _;
    let mut out = std::io::stdout().lock();
    out.write_all(format!("{line}\n").as_bytes()).unwrap();
    out.flush().unwrap();
}

/// A connected pair of Unix sockets.
fn pair() -> (OwnedFd, OwnedFd) {
    let mut fds = [0; 2];
    // SAFETY: `fds` is a local array of two that outlives the call, which writes both.
    let done = unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, fds.as_mut_ptr()) };
    assert_eq!(done, 0, "socketpair: {}", std::io::Error::last_os_error());
    // SAFETY: both are the sockets just made, each owned by nothing else.
    unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
}

fn this() -> PathBuf {
    std::env::current_exe().unwrap()
}

/// The grandchild's ID, as the leader or the host printed it, after what the test harness
/// writes on the same line.
fn grandchild(text: &str) -> Option<u32> {
    text.lines()
        .find_map(|line| line.split_once("grandchild ")?.1.trim().parse().ok())
}

/// `Some` once the process `pid`, which runs this test binary, has ended, within `patience`.
fn gone(pid: u32, patience: Duration) -> Option<()> {
    let deadline = Instant::now() + patience;
    loop {
        let runs = start_time(pid).ok().flatten().is_some() && runs_this(pid);
        if !runs {
            return Some(());
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Whether the process `pid` runs this test binary, so that one that took its ID is never
/// signalled.
fn runs_this(pid: u32) -> bool {
    let Ok(pid) = libc::c_int::try_from(pid) else {
        return false;
    };
    let mut buffer = vec![0_u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let size = u32::try_from(buffer.len()).unwrap_or(0);
    // SAFETY: `buffer` is valid for `size` bytes, and the call writes at most that many.
    let written = unsafe { libc::proc_pidpath(pid, buffer.as_mut_ptr().cast(), size) };
    let Ok(written) = usize::try_from(written) else {
        return false;
    };
    buffer.truncate(written);
    written > 0
        && Path::new(OsStr::from_bytes(&buffer)).canonicalize().ok() == this().canonicalize().ok()
}
