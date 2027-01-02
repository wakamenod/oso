//! A child of a terminal that is left halted before its first instruction (ADR 0371). `SIGCONT` plays the debugger.
//!
//! Must not depend on: a debugger.

use std::path::Path;

use super::*;
use crate::process::{Signal, start_time};

fn halted(script: &str) -> (Master, Child) {
    let (master, slave) = open(SIZE).unwrap();
    let slave = slave.halting().unwrap();
    let sh = sh();
    let args = ["-c".into(), script.into()];
    let set: [(&str, &OsStr); 1] = [("OF_OURS", "a b".as_ref())];
    let child = spawn(&Spawn {
        cwd: Some(Path::new("/usr/bin")),
        ..request(&sh, &args, &set, Some(&slave))
    });
    (master, child.unwrap())
}

/// Lets it go, as a debugger does.
fn goes_on(child: &Child) {
    let number = child.id().to_string();
    let kill = Executable::absolute("/bin/kill").unwrap();
    let args = ["-CONT".into(), number.into()];
    let (_master, slave) = open(SIZE).unwrap();
    let mut sent = spawn(&request(&kill, &args, &[], Some(&slave))).unwrap();
    assert!(sent.wait().unwrap().success());
}

fn says_nothing(master: &Master) {
    std::thread::sleep(Duration::from_millis(300));
    let error = master.read(&mut [0; 100]).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
}

#[test]
fn it_is_the_program_already_and_runs_nothing_until_it_is_let_go() {
    let (master, mut child) = halted("echo first; read line");
    // The start returned, so it is the shell and no longer a copy of this process.
    let ps = Executable::absolute("/bin/ps").unwrap();
    let args = ["-o", "comm=", "-p"].map(OsString::from);
    let args = [&args[..], &[child.id().to_string().into()]].concat();
    let (names, slave) = open(SIZE).unwrap();
    let mut asked = spawn(&request(&ps, &args, &[], Some(&slave))).unwrap();
    // Held until the line is read: macOS can drop the last words of a program that ends with its terminal.
    assert_eq!(read_until(&names, "\n").trim(), "/bin/sh");
    drop(slave);
    asked.wait().unwrap();
    says_nothing(&master);
    assert!(!child.exited().unwrap());
    let began = start_time(child.id()).unwrap();

    goes_on(&child);
    read_until(&master, "first");
    assert_eq!(start_time(child.id()).unwrap(), began);
    hang_up(&master, child);
}

#[test]
fn it_differs_from_any_other_child_in_nothing_that_it_can_see() {
    // What is open is told by number: the shell's own and what it holds for the list go.
    let script = "pwd; umask; ulimit -a; id; env | sort; stty size; ps -o nice=,tty=,sess=,stat= -p $$ | \
         sed s/$(tty | sed s,/dev/tty,,)/TTY/; trap; for fd in 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do \
         (eval \"exec 2>/dev/null; : <&$fd\") && echo open $fd; done; kill -l >/dev/null; echo done; read line";
    let (first, plain) = {
        let (master, slave) = open(SIZE).unwrap();
        let sh = sh();
        let args = ["-c".into(), script.into()];
        let set: [(&str, &OsStr); 1] = [("OF_OURS", "a b".as_ref())];
        let child = spawn(&Spawn {
            cwd: Some(Path::new("/usr/bin")),
            ..request(&sh, &args, &set, Some(&slave))
        });
        (master, child.unwrap())
    };
    let (second, halted) = halted(script);
    goes_on(&halted);
    let (plainly, after) = (read_until(&first, "done"), read_until(&second, "done"));
    assert!(
        plainly.contains("/usr/bin") && plainly.contains("OF_OURS=a b"),
        "{plainly}"
    );
    assert_eq!(after, plainly);
    // Both wait for a line, as macOS can drop the last words of a program that ends.
    hang_up(&first, plain);
    hang_up(&second, halted);
}

#[test]
fn signals_end_it_while_it_is_halted() {
    for signal in [Signal::Terminate, Signal::Kill] {
        let (_master, mut child) = halted("echo first");
        child.signal_group(signal).unwrap();
        assert!(!child.wait().unwrap().success());
    }
    let (master, child) = halted("echo first");
    hang_up(&master, child);
    // And so does a terminal that closes, as when this process is gone.
    let (master, mut child) = halted("echo first");
    drop(master);
    assert!(!child.wait().unwrap().success());
}

#[test]
fn a_program_that_cannot_start_is_an_error_and_leaves_no_child() {
    let (_master, slave) = open(SIZE).unwrap();
    let slave = slave.halting().unwrap();
    let none = Executable::absolute("/bin/sh").unwrap();
    let gone = Spawn {
        cwd: Some(Path::new("/nowhere/at/all")),
        ..request(&none, &[], &[], Some(&slave))
    };
    assert_eq!(spawn(&gone).unwrap_err().kind(), io::ErrorKind::NotFound);
    let directory = std::env::temp_dir().join(format!("oso-halted-{}", std::process::id()));
    std::fs::write(&directory, "no program").unwrap();
    std::fs::set_permissions(
        &directory,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let no_program = Executable::absolute(&directory).unwrap();
    let error = spawn(&request(&no_program, &[], &[], Some(&slave))).unwrap_err();
    std::fs::remove_file(&directory).unwrap();
    assert!(error.raw_os_error().is_some(), "{error}");
}
