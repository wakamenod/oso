//! The child's end that a master keeps on macOS: the last words of a program that ends at once
//! are read however late, the terminal's end is seen all the same, and a master another
//! instance sent holds that end again without ever hiding the terminal's end. Elsewhere a
//! master keeps nothing.
//!
//! Must not depend on: `control` or `text`.

use super::*;

/// Later than macOS waits for a reader before it drops what the last holder left (0.6 s).
const LATE: Duration = Duration::from_millis(1200);

/// `program` with `args` in a new terminal whose master keeps what it should.
fn kept(program: &str, args: &[&str]) -> (Master, Child) {
    let (mut master, slave) = open(SIZE).unwrap();
    let program = Executable::absolute(program).unwrap();
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let child = spawn(&request(&program, &args, &[], Some(&slave))).unwrap();
    master.keep(slave);
    (master, child)
}

/// The master as the next instance has it, once this one's is closed.
fn sent(master: Master) -> Master {
    let fd = master.try_clone_fd().unwrap();
    drop(master);
    Master::from_fd(fd).unwrap()
}

#[test]
fn the_last_words_are_read_however_late() {
    let (master, mut child) = kept("/bin/echo", &["last-word"]);
    std::thread::sleep(LATE);
    assert_eq!(read_until(&master, "").trim(), "last-word");
    assert!(child.wait().unwrap().success());
}

#[test]
fn only_macos_keeps_the_end() {
    let (master, child) = kept("/bin/sh", &["-c", "echo up; read x"]);
    read_until(&master, "up");
    assert_eq!(master.0.keeps(), cfg!(target_os = "macos"));
    let master = sent(master);
    assert_eq!(master.0.keeps(), cfg!(target_os = "macos"));
    hang_up(&master, child);
}

#[test]
#[cfg(target_os = "macos")]
fn a_child_left_behind_does_not_hide_the_end() {
    // It ignores the hang-up, and holds the terminal for longer than `PATIENCE`.
    let script = "(trap '' HUP; exec sleep 15) & echo $!";
    let (master, mut child) = kept("/bin/sh", &["-c", script]);
    let began = Instant::now();
    let said = read_until(&master, "");
    assert!(began.elapsed() < PATIENCE, "{said}");
    child.wait().unwrap();
    let left: libc::pid_t = said.trim().parse().unwrap();
    // SAFETY: a plain number, of a process this test started, which runs for some seconds more.
    unsafe { libc::kill(left, libc::SIGKILL) };
}

#[test]
#[cfg(target_os = "macos")]
fn a_program_that_closes_its_streams_ends_the_terminal_when_it_ends() {
    let script = "echo up; exec <&- >&- 2>&-; sleep 1";
    let (master, mut child) = kept("/bin/sh", &["-c", script]);
    read_until(&master, "up");
    let (_waker, wakeup) = wake_pair().unwrap();
    let soon = Some(Duration::from_millis(200));
    let ready = master.wait(&wakeup, false, soon).unwrap();
    if ready.readable {
        // The rest of the line, and not the end.
        assert_ne!(master.read(&mut [0; 100]).unwrap_or(1), 0);
    }
    read_until(&master, "");
    child.wait().unwrap();
}

#[test]
fn a_closed_master_ends_the_child() {
    let (master, mut child) = kept("/bin/sh", &["-c", "echo up; read x; sleep 100"]);
    read_until(&master, "up");
    drop(master);
    let status = child.wait().unwrap();
    assert!(!status.success(), "{status:?}");
}

#[test]
fn a_master_that_was_sent_reads_the_last_words_however_late() {
    // `head` ends at the line it is sent, and prints it: once by the echo, once by itself.
    let (master, mut child) = kept("/usr/bin/head", &["-n", "1"]);
    let master = sent(master);
    assert_eq!(master.write(b"last-word\r").unwrap(), 10);
    std::thread::sleep(LATE);
    assert_eq!(read_until(&master, "").matches("last-word").count(), 2);
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_master_sent_after_the_end_still_sees_it() {
    let (master, mut child) = kept("/bin/sh", &["-c", "exit 0"]);
    read_until(&master, "");
    child.wait().unwrap();
    let master = sent(master);
    assert!(!master.0.keeps());
    read_until(&master, "");
}

#[test]
#[cfg(target_os = "macos")]
fn a_master_sent_while_the_child_ends_still_sees_the_end() {
    use crate::process::started::in_its_exit;
    // From the first step of its exit on, a little later each time. Without the look after the
    // open this hangs. A look at the terminal's session alone is wrong too, but so seldom (13 of
    // 66,000 runs of a program made for it) that this does not show it.
    for step in 0..100 {
        let (master, mut child) = kept("/bin/cat", &[]);
        child.kill().unwrap();
        while in_its_exit(child.id()).unwrap() == Some(false) {
            std::hint::spin_loop();
        }
        let until = Instant::now() + Duration::from_micros(4 * step);
        while Instant::now() < until {
            std::hint::spin_loop();
        }
        let master = sent(master);
        read_until(&master, "");
        child.wait().unwrap();
    }
}

#[test]
#[cfg(target_os = "macos")]
fn a_master_sent_while_no_group_is_in_the_foreground_keeps_the_end() {
    // The leader gives the terminal to a job's group, which ends, and goes on without it.
    let perl = "$SIG{TTOU} = 'IGNORE'; use POSIX; my $j = fork; \
                if (!$j) { setpgid(0, 0); select(undef, undef, undef, 0.1); _exit(0) } \
                setpgid($j, $j); tcsetpgrp(0, $j); waitpid($j, 0); \
                syswrite(STDOUT, \"alone\\n\"); sleep 1; syswrite(STDOUT, \"last-word\\n\")";
    let (master, mut child) = kept("/usr/bin/perl", &["-e", perl]);
    read_until(&master, "alone");
    let master = sent(master);
    assert!(master.0.keeps());
    std::thread::sleep(Duration::from_secs(1) + LATE);
    assert!(read_until(&master, "").contains("last-word"));
    child.wait().unwrap();
}

#[test]
#[cfg(target_os = "macos")]
fn a_master_sent_while_root_runs_in_it_keeps_nothing_and_sees_the_end() {
    // `top` is setuid root, and ends by itself after its second look.
    let (master, mut child) = kept("/usr/bin/top", &["-l", "2", "-s", "1", "-n", "1"]);
    read_until(&master, "Processes");
    let master = sent(master);
    assert!(!master.0.keeps());
    read_until(&master, "");
    child.wait().unwrap();
}

#[test]
#[cfg(target_os = "macos")]
fn no_other_terminal_has_the_name_while_the_master_is_open() {
    use std::os::unix::fs::MetadataExt;
    let (master, mut child) = kept("/bin/sh", &["-c", "exit 0"]);
    read_until(&master, "");
    child.wait().unwrap();
    // The system gives the lowest free number, so a freed one would be among these.
    let number = |master: &Master| master.0.0.metadata().unwrap().rdev() & 0xff_ffff;
    let ours = number(&master);
    let others: Vec<_> = (0..40).map(|_| open(SIZE).unwrap()).collect();
    for (other, slave) in &others {
        assert_ne!(number(other), ours);
        // A master and its child's end have one number.
        let end = std::fs::File::from(slave.0.fd.try_clone().unwrap());
        assert_eq!(end.metadata().unwrap().rdev() & 0xff_ffff, number(other));
    }
}
