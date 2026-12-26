//! A script that a test writes and then starts, as a stand-in for a real program.
//!
//! Must not depend on: `app` or any feature, so that every module's tests can use it.
//!
//! Linux starts no file that a process holds open for writing (`ETXTBSY`). Were this process to
//! write the script, a child that another test starts at that moment would hold a copy of the
//! descriptor until its own `exec`, and the script's start could fail. So a shell writes it: this
//! process never holds it open, and once the shell has ended nobody does. macOS starts it anyway.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};

/// Writes the script `text` to `path`, over what is there, for everyone to run.
#[track_caller]
pub(crate) fn write(path: &Path, text: &str) {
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
}
