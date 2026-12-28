//! A script that a test writes and then starts, as a stand-in for a real program.
//!
//! Must not depend on: `app` or any feature, so that every module's tests can use it.
//!
//! Linux starts no file that a process holds open for writing (`ETXTBSY`). Were this process to
//! write the script, a child that another test starts at that moment would hold a copy of the
//! descriptor until its own `exec`, and the script's start could fail. So a shell writes it: this
//! process never holds it open, and once the shell has ended nobody does. macOS starts it anyway.
//!
//! macOS checks a new executable at its first start, one after another for the whole Mac, which
//! took over 10 s on a busy one. So each script is started once as it is written, before any limit
//! of the code a test runs counts. The script's own lines do not run then.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

/// The one argument of a script's first start, which ends it before its own lines.
const FIRST: &str = "--first-start-of-a-stand-in";

/// What [`write`] writes for the script `text`: its first start ends before its own lines.
#[track_caller]
pub(crate) fn as_written(text: &str) -> String {
    let lines = (text.strip_prefix("#!/bin/sh\n")).expect("a script for /bin/sh");
    format!("#!/bin/sh\n[ \"$1\" = {FIRST} ] && exit 0\n{lines}")
}

/// Writes the `sh` script `text` to `path`, over what is there, for everyone to run, and starts it
/// once ([`first_start`]).
#[track_caller]
pub(crate) fn write(path: &Path, text: &str) {
    let text = as_written(text);
    let mut shell = spawn(&Spawn {
        executable: &Executable::absolute("/bin/sh").unwrap(),
        args: &[
            "-c".into(),
            "exec cat > \"$1\"".into(),
            "sh".into(),
            path.into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Piped,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let mut stdin = shell.stdin.take().unwrap();
    stdin.write_all(text.as_bytes()).unwrap();
    drop(stdin);
    assert!(shell.wait().unwrap().success(), "{}", path.display());
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    first_start(path);
}

/// Starts the script at `path`, which [`write`] wrote, and waits for its end, however long that
/// takes. None of its own lines run.
#[track_caller]
pub(crate) fn first_start(path: &Path) {
    let mut script = spawn(&Spawn {
        executable: &Executable::absolute(path).unwrap(),
        args: &[FIRST.into()],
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
    .unwrap();
    assert!(script.wait().unwrap().success(), "{}", path.display());
}
