//! Tests of terminals on Unix, with children of `/bin/sh`.
//!
//! Must not depend on: `control` or `text`.

mod kept;

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::ExitStatusExt;
use std::time::{Duration, Instant};

use super::{Master, Ready, Size, Slave, open, wait_readable, wake_pair};
use crate::process::tests::HOLDS;
use crate::process::{Child, Executable, Sink, Source, Spawn, account_shell, spawn};

#[cfg(target_os = "macos")]
mod halted;

const SIZE: Size = Size {
    rows: 24,
    columns: 80,
    width: 0,
    height: 0,
};

/// How long a test waits for a child before it fails.
const PATIENCE: Duration = Duration::from_secs(10);

fn request<'a>(
    sh: &'a Executable,
    args: &'a [OsString],
    set: &'a [(&'a str, &'a OsStr)],
    terminal: Option<&'a Slave>,
) -> Spawn<'a> {
    Spawn {
        executable: sh,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Inherit,
        stderr: Sink::Inherit,
        own_process_group: false,
        own_session: false,
        set,
        terminal,
        pass_fd: None,
        args_logged: true,
    }
}

fn sh() -> Executable {
    Executable::absolute("/bin/sh").unwrap()
}

/// `script` run by `/bin/sh` in a new terminal, with `set` added.
fn start_with(script: &str, set: &[(&str, &OsStr)]) -> (Master, Child) {
    let (master, slave) = open(SIZE).unwrap();
    let sh = sh();
    let args = ["-c".into(), script.into()];
    let child = spawn(&request(&sh, &args, set, Some(&slave))).unwrap();
    drop(slave);
    (master, child)
}

fn start(script: &str) -> (Master, Child) {
    start_with(script, &[])
}

/// What the child writes until `needle` appears, or the terminal ends if
/// `needle` is empty.
fn read_until(master: &Master, needle: &str) -> String {
    let (_waker, wakeup) = wake_pair().unwrap();
    let deadline = Instant::now() + PATIENCE;
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let text = String::from_utf8_lossy(&seen).into_owned();
        if !needle.is_empty() && text.contains(needle) {
            return text;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "waited for {needle:?}, saw {text:?}");
        if !master.wait(&wakeup, false, Some(left)).unwrap().readable {
            continue;
        }
        match master.read(&mut buf) {
            Ok(0) if needle.is_empty() => return text,
            Ok(0) => panic!("the terminal ended before {needle:?}: {text:?}"),
            Ok(n) => seen.extend_from_slice(&buf[..n]),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("{error}"),
        }
    }
}

/// Ends a child that waits, as closing its terminal does.
fn hang_up(master: &Master, mut child: Child) {
    master.hang_up().unwrap();
    let deadline = Instant::now() + PATIENCE;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            child.kill().unwrap();
            panic!("the hang-up did not end the child: {:?}", child.wait());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(status.signal(), Some(libc::SIGHUP), "{status:?}");
}

#[test]
fn a_child_runs_in_the_terminal_at_its_size() {
    let (master, mut child) = start(
        "stty size; test -t 0 && test -t 1 && test -t 2 && echo streams; echo ctty >/dev/tty",
    );
    let text = read_until(&master, "");
    assert!(text.contains("24 80"), "{text:?}");
    assert!(text.contains("streams"), "{text:?}");
    assert!(
        text.contains("ctty"),
        "the slave is its controlling terminal: {text:?}"
    );
    assert!(child.wait().unwrap().success());
}

#[test]
fn the_child_leads_its_session_and_a_hang_up_ends_it() {
    let (master, child) = start("echo ready; exec sleep 60");
    read_until(&master, "ready");
    assert_eq!(master.foreground_group().unwrap(), Some(child.id()));
    hang_up(&master, child);
}

#[test]
fn a_child_does_not_keep_the_spawning_threads_signal_mask() {
    let (master, child) = std::thread::spawn(|| {
        let mut blocked = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        // SAFETY: `sigemptyset` fills `blocked`, `sigaddset` adds to it, and
        // `pthread_sigmask` reads it; it changes the mask of this short-lived thread
        // only.
        unsafe {
            libc::sigemptyset(blocked.as_mut_ptr());
            libc::sigaddset(blocked.as_mut_ptr(), libc::SIGHUP);
            libc::sigaddset(blocked.as_mut_ptr(), libc::SIGINT);
            libc::pthread_sigmask(libc::SIG_BLOCK, blocked.as_ptr(), std::ptr::null_mut());
        }
        start("echo ready; exec sleep 60")
    })
    .join()
    .unwrap();
    read_until(&master, "ready");
    hang_up(&master, child);
}

#[test]
fn a_resize_reaches_the_child() {
    let (master, child) = start("trap 'stty size' WINCH; echo ready; while :; do sleep 0.1; done");
    read_until(&master, "ready");
    master
        .resize(Size {
            rows: 30,
            columns: 100,
            width: 800,
            height: 600,
        })
        .unwrap();
    read_until(&master, "30 100");
    hang_up(&master, child);
}

#[test]
fn what_is_written_reaches_the_child() {
    let (master, mut child) = start("read line; echo \"got $line\"");
    let mut input: &[u8] = b"hello\n";
    while !input.is_empty() {
        match master.write(input) {
            Ok(n) => input = &input[n..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => panic!("{error}"),
        }
    }
    read_until(&master, "got hello");
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_password_prompt_is_seen_and_raw_reads_are_not() {
    let (master, child) = start(
        "echo ready; read line; stty -echo; echo off; read line; stty raw; echo raw; exec sleep 60",
    );
    read_until(&master, "ready");
    assert!(!master.reads_secret().unwrap());
    master.write(b"\n").unwrap();
    read_until(&master, "off");
    assert!(master.reads_secret().unwrap());
    master.write(b"\n").unwrap();
    read_until(&master, "raw");
    assert!(!master.reads_secret().unwrap());
    hang_up(&master, child);
}

#[test]
fn only_echo_off_with_line_editing_reads_a_secret() {
    use super::unix::reads_secret;
    assert!(reads_secret(libc::ICANON));
    assert!(!reads_secret(libc::ICANON | libc::ECHO));
    assert!(!reads_secret(0));
    assert!(!reads_secret(libc::ECHO));
}

#[test]
fn an_idle_terminal_would_block() {
    let (master, _slave) = open(SIZE).unwrap();
    let error = master.read(&mut [0; 16]).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn no_other_child_inherits_either_end() {
    let (master, slave) = open(SIZE).unwrap();
    let fds = [master.0.0.as_raw_fd(), slave.0.fd.as_raw_fd()];
    let script = format!(
        "{HOLDS}; for fd in {} {}; do holds $fd && echo leaked $fd; done; true",
        fds[0], fds[1]
    );
    let sh = sh();
    let args = ["-c".into(), script.into()];
    let mut child = spawn(&Spawn {
        stdout: Sink::Piped,
        ..request(&sh, &args, &[], None)
    })
    .unwrap();
    let mut output = String::new();
    io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut output).unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(output, "", "{fds:?}");
}

#[test]
fn variables_set_by_value_reach_the_child_over_the_allowlist() {
    let set = [
        ("TERM", OsStr::new("xterm-256color")),
        ("OSO_TEST_VALUE", OsStr::new("a b")),
    ];
    let (master, mut child) = start_with("echo \"[$TERM] [$OSO_TEST_VALUE]\"", &set);
    let text = read_until(&master, "]\r\n");
    assert!(text.contains("[xterm-256color] [a b]"), "{text:?}");
    assert!(child.wait().unwrap().success());
}

#[test]
fn some_names_may_not_be_set() {
    let sh = sh();
    for name in [
        "",
        "A=B",
        "A\0B",
        "PATH",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "DYLD_INSERT_LIBRARIES",
    ] {
        let set = [(name, OsStr::new("x"))];
        let error = spawn(&request(&sh, &[], &set, None)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
    }
}

#[test]
fn a_child_in_a_terminal_takes_no_other_streams_or_group() {
    let (_master, slave) = open(SIZE).unwrap();
    let sh = sh();
    let base = request(&sh, &[], &[], Some(&slave));
    for request in [
        Spawn {
            stdout: Sink::Piped,
            ..base
        },
        Spawn {
            stderr: Sink::Null,
            ..base
        },
        Spawn {
            own_process_group: true,
            own_session: false,
            ..base
        },
        Spawn {
            stdin: Source::Piped,
            ..base
        },
    ] {
        let error = spawn(&request).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }
}

#[test]
fn a_waker_wakes_the_wait_and_never_blocks() {
    let (master, _slave) = open(SIZE).unwrap();
    let (waker, wakeup) = wake_pair().unwrap();
    let short = Some(Duration::from_millis(10));
    assert_eq!(
        master.wait(&wakeup, false, short).unwrap(),
        Ready::default()
    );
    let other = waker.clone();
    std::thread::spawn(move || other.wake().unwrap())
        .join()
        .unwrap();
    let ready = master.wait(&wakeup, false, Some(PATIENCE)).unwrap();
    assert!(ready.woken && !ready.readable, "{ready:?}");
    // Wakes not yet seen are one byte in the pipe.
    for _ in 0..1000 {
        waker.wake().unwrap();
    }
    let mut buf = [0u8; 16];
    assert_eq!(io::Read::read(&mut &wakeup.0.reader, &mut buf).unwrap(), 1);
    waker
        .0
        .0
        .pending
        .store(false, std::sync::atomic::Ordering::Release);
    waker.wake().unwrap();
    assert!(master.wait(&wakeup, false, short).unwrap().woken);
    assert!(
        !master.wait(&wakeup, false, short).unwrap().woken,
        "drained"
    );
    assert!(master.wait(&wakeup, true, short).unwrap().writable);
}

#[test]
fn a_dropped_waker_does_not_end_the_wait() {
    let (master, _slave) = open(SIZE).unwrap();
    let (waker, wakeup) = wake_pair().unwrap();
    drop(waker);
    let short = Some(Duration::from_millis(10));
    assert_eq!(
        master.wait(&wakeup, false, short).unwrap(),
        Ready::default()
    );
}

#[test]
fn a_descriptor_left_open_on_exec_reaches_no_terminal_child() {
    let file = std::fs::File::open("/dev/null").unwrap();
    // SAFETY: `F_DUPFD` copies a descriptor `file` keeps open to a free number from 200 up,
    // without close-on-exec, and touches no memory.
    let fd = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD, 200) };
    assert!(fd >= 200, "{}", io::Error::last_os_error());
    // SAFETY: `fd` was just made, and nothing else owns it.
    let leaky = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) };
    // The shell's own descriptor 7 shows that the check can see one.
    let script = format!(
        "{HOLDS}; exec 7</dev/null; holds 7 && echo seen; holds {fd} && echo leaked; echo done"
    );
    let (master, mut child) = start(&script);
    let text = read_until(&master, "done");
    assert!(text.contains("seen"), "{text:?}");
    assert!(!text.contains("leaked"), "{text:?}");
    child.wait().unwrap();
    drop(leaky);
}

#[test]
fn hang_up_never_signals_everything_or_oso() {
    use super::unix::group_to_signal;
    assert_eq!(group_to_signal(0, 42), None);
    assert_eq!(group_to_signal(1, 42), None);
    assert_eq!(group_to_signal(42, 42), None);
    assert_eq!(group_to_signal(u32::MAX, 42), None);
    assert_eq!(group_to_signal(43, 42), Some(43));
}

#[test]
fn names_passed_by_name_are_refused_too() {
    let sh = sh();
    for name in ["LD_PRELOAD", "DYLD_INSERT_LIBRARIES", "PATH"] {
        let error = spawn(&Spawn {
            inherit: &[name],
            stdin: Source::Closed,
            ..request(&sh, &[], &[], None)
        })
        .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{name:?}");
    }
}

#[test]
fn the_account_shell_is_an_absolute_path_if_any() {
    if let Some(shell) = account_shell() {
        assert!(shell.is_absolute(), "{}", shell.display());
    }
}

mod handed {
    use std::io::Write;
    use std::os::fd::AsRawFd;
    use std::time::{Duration, Instant};

    use super::super::{Master, Size, open};

    const SIZE: Size = Size {
        rows: 24,
        columns: 80,
        width: 0,
        height: 0,
    };

    /// What `master` reads within a second.
    fn read_some(master: &Master) -> Vec<u8> {
        let mut got = Vec::new();
        let mut buf = [0u8; 256];
        let since = Instant::now();
        while got.is_empty() && since.elapsed() < Duration::from_secs(1) {
            match master.read(&mut buf) {
                Ok(n) => got.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(e) => panic!("{e}"),
            }
        }
        got
    }

    #[test]
    fn a_master_cloned_and_adopted_reads_what_the_slave_writes() {
        let (master, slave) = open(SIZE).unwrap();
        let fd = master.try_clone_fd().unwrap();
        // SAFETY: `F_GETFD` reads the flags of a descriptor `fd` keeps open.
        let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
        assert!(flags & libc::FD_CLOEXEC != 0, "the clone is close-on-exec");
        let adopted = Master::from_fd(fd).unwrap();
        drop(master);
        let mut slave = std::fs::File::from(slave.0.fd);
        slave.write_all(b"after\n").unwrap();
        assert!(!read_some(&adopted).is_empty(), "the adopted master reads");
        // A size set through it is the terminal's.
        adopted.resize(Size { rows: 30, ..SIZE }).unwrap();
    }

    #[test]
    fn only_a_terminals_master_is_adopted() {
        let (reader, _writer) = std::io::pipe().unwrap();
        let error = Master::from_fd(reader.into()).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        let (_master, slave) = open(SIZE).unwrap();
        assert!(Master::from_fd(slave.0.fd).is_err(), "a slave is no master");
    }
}

/// A descriptor passed to a child (ADR 0133): it is the child's 3, and nothing else of this
/// process reaches the child, even a descriptor made without close-on-exec.
mod passed {
    use std::io::Read;
    use std::os::fd::{AsFd, AsRawFd, FromRawFd};

    use super::{HOLDS, sh};
    use crate::process::{PassedFd, Sink, Source, Spawn, spawn};

    /// What `script` writes to its descriptor 3, given the writing end of a pipe there.
    fn run(script: &str) -> String {
        let (mut reader, writer) = std::io::pipe().unwrap();
        let sh = sh();
        let args = ["-c".into(), script.into()];
        let mut child = spawn(&Spawn {
            executable: &sh,
            args: &args,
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
            pass_fd: Some(PassedFd::new(writer.as_fd())),
            args_logged: true,
        })
        .unwrap();
        drop(writer);
        let mut out = String::new();
        reader.read_to_string(&mut out).unwrap();
        assert!(child.wait().unwrap().success());
        out
    }

    #[test]
    fn the_child_writes_to_its_descriptor_3() {
        assert_eq!(run("echo passed >&3"), "passed\n");
    }

    #[test]
    fn a_descriptor_without_close_on_exec_does_not_reach_the_child() {
        let (_reader, pipe) = std::io::pipe().unwrap();
        // A copy without close-on-exec, high: at 3 it would be the child's passed descriptor,
        // and a shell keeps its own copies at 10 and up while it redirects, so the check asks
        // whether the number is open without a redirection of its own.
        // SAFETY: `F_DUPFD` copies a descriptor `pipe` keeps open to a free number from 200 up,
        // without close-on-exec, and touches no memory.
        let fd = unsafe { libc::fcntl(pipe.as_raw_fd(), libc::F_DUPFD, 200) };
        assert!(fd >= 200, "{}", std::io::Error::last_os_error());
        // SAFETY: `fd` was just made by the call above, and nothing else owns it.
        let _leak = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) };
        let script = format!("{HOLDS}; if holds {fd}; then echo leaked; else echo closed; fi >&3");
        assert_eq!(run(&script), "closed\n");
    }

    #[test]
    fn a_terminal_child_gets_no_passed_descriptor() {
        let (_reader, writer) = std::io::pipe().unwrap();
        let (_master, slave) = super::open(super::SIZE).unwrap();
        let sh = sh();
        let mut request = super::request(&sh, &[], &[], Some(&slave));
        request.pass_fd = Some(PassedFd::new(writer.as_fd()));
        assert!(spawn(&request).is_err());
    }
}

#[test]
fn a_pipe_is_waited_for_until_it_can_be_read_is_woken_or_ends() {
    use std::io::{Read, Write};
    use std::os::fd::AsFd;
    let (mut reader, mut writer) = io::pipe().unwrap();
    let (waker, wakeup) = wake_pair().unwrap();
    let short = Some(Duration::from_millis(20));
    assert_eq!(
        wait_readable(reader.as_fd(), &wakeup, short).unwrap(),
        Ready::default(),
        "nothing yet"
    );
    waker.wake().unwrap();
    let woken = wait_readable(reader.as_fd(), &wakeup, None).unwrap();
    assert!(woken.woken && !woken.readable, "{woken:?}");
    assert_eq!(
        wait_readable(reader.as_fd(), &wakeup, short).unwrap(),
        Ready::default(),
        "the wake was emptied"
    );
    writer.write_all(b"line\n").unwrap();
    let ready = wait_readable(reader.as_fd(), &wakeup, None).unwrap();
    assert!(ready.readable && !ready.writable, "{ready:?}");
    let mut buf = [0; 16];
    assert_eq!(reader.read(&mut buf).unwrap(), 5);
    drop(writer);
    assert!(
        wait_readable(reader.as_fd(), &wakeup, None)
            .unwrap()
            .readable,
        "its end"
    );
    assert_eq!(reader.read(&mut buf).unwrap(), 0);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_halted_start_is_refused_elsewhere() {
    let (_master, slave) = open(SIZE).unwrap();
    assert_eq!(
        slave.halting().unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
}
