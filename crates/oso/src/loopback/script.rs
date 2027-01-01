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
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use oso_platform::process::{Executable, Sink, Source, Spawn, spawn, start_time};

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

/// The one program of all the stand-ins of [`write_linked`], in a folder that no test has.
// `cfg(test)` again, as this file is a test module only through `loopback.rs`: the architecture test
// sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static PROGRAM: Mutex<Option<PathBuf>> = Mutex::new(None);

/// What the program does: it runs the lines beside the link it was started as.
const RUNS_ITS_LINES: &str = "#!/bin/sh\n. \"$0.lines\"\n";

/// What the name of the program's folder begins with; the number of the process follows.
const FOLDER: &str = "oso-stand-ins-program-";

/// Writes the program, and takes away those of test processes that have ended, as nothing does at a
/// process's end.
fn program() -> PathBuf {
    let temp = std::env::temp_dir();
    clear_ended(&temp);
    let folder = temp.join(format!("{FOLDER}{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir(&folder).unwrap();
    let program = folder.join("program");
    write(&program, RUNS_ITS_LINES);
    fs::set_permissions(&program, fs::Permissions::from_mode(0o555)).unwrap();
    program
}

/// Removes the program's folders in `temp` whose process is surely gone.
fn clear_ended(temp: &Path) {
    for entry in fs::read_dir(temp).unwrap().flatten() {
        let name = entry.file_name();
        let number = name.to_str().and_then(|name| name.strip_prefix(FOLDER));
        let Some(pid) = number.and_then(|number| number.parse().ok()) else {
            continue;
        };
        if matches!(start_time(pid), Ok(None)) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// As [`write`], for a script that the test needs to run where it is. Its lines are in the file `PATH.lines`,
/// which is no program, and `path` links to one program that all of these share: so macOS checks one new
/// program, and not one for each test, which are waited for one after another. `$0` and the arguments are
/// as they would be.
///
/// Not for a script that must not run, as a hook of a hostile repository: moved or copied without its lines
/// it does nothing, and the test would prove nothing. Nobody may write to `path` or change its mode, as it is
/// the others' program too; it is read-only for that.
#[track_caller]
pub(crate) fn write_linked(path: &Path, text: &str) {
    let lines = (text.strip_prefix("#!/bin/sh\n")).expect("a script for /bin/sh");
    let beside = |end: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(end);
        PathBuf::from(name)
    };
    // Whole at once, as an earlier one may be running.
    fs::write(beside(".lines.new"), lines).unwrap();
    fs::rename(beside(".lines.new"), beside(".lines")).unwrap();
    let _ = fs::remove_file(path);
    // Held while it is written and checked, as the others need it too.
    let mut shared = PROGRAM.lock().unwrap_or_else(PoisonError::into_inner);
    fs::hard_link(shared.get_or_insert_with(program), path).unwrap();
}

/// Starts the script at `path`, which [`write`] wrote, and waits for its end, however long that
/// takes. None of its own lines run.
#[track_caller]
fn first_start(path: &Path) {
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

/// Each runs its own lines, as a file of its own would, also once another's were written again.
#[test]
fn stand_ins_that_share_a_program_run_their_own_lines() {
    use std::io::Read as _;
    use std::os::unix::fs::MetadataExt as _;
    let dir = std::env::temp_dir().join(format!("oso-loopback-linked-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let (one, two) = (dir.join("one it's"), dir.join("two"));
    write_linked(&one, "#!/bin/sh\necho \"one $0 $*\"\nexit 3\n");
    write_linked(
        &two,
        "#!/bin/sh\necho two; read -r l; echo \"$l\"; kill -9 $$\n",
    );
    let run = |program: &Path| {
        let mut child = spawn(&Spawn {
            executable: &Executable::absolute(program).unwrap(),
            args: &["a".into(), "b c".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let _ = child.stdin.take().unwrap().write_all(b"in\n");
        let mut said = String::new();
        let mut out = child.stdout.take().unwrap();
        out.read_to_string(&mut said).unwrap();
        (said, child.wait().unwrap().code())
    };
    let first = format!("one {} a b c\n", one.display());
    assert_eq!(run(&one), (first.clone(), Some(3)));
    assert_eq!(run(&two), ("two\nin\n".into(), None));
    write_linked(&two, "#!/bin/sh\necho again\n");
    assert_eq!(run(&two), ("again\n".into(), Some(0)));
    assert_eq!(run(&one), (first, Some(3)));
    let inode = |path| fs::metadata(path).unwrap().ino();
    assert_eq!(inode(&one), inode(&two));
    fs::remove_dir_all(&dir).unwrap();
}

/// A folder goes only if its process has ended, and nothing else does.
#[test]
fn the_programs_of_ended_processes_are_cleared() {
    let dir = std::env::temp_dir().join(format!("oso-loopback-ended-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    // More than any system numbers its processes with.
    let ended = format!("{FOLDER}99999999");
    let stays = [
        format!("{FOLDER}{}", std::process::id()),
        format!("{FOLDER}99999999-more"),
        FOLDER.to_owned(),
        "another-99999999".to_owned(),
    ];
    for name in stays.iter().chain([&ended]) {
        fs::create_dir_all(dir.join(name)).unwrap();
        fs::write(dir.join(name).join("program"), "").unwrap();
    }
    clear_ended(&dir);
    assert!(!dir.join(&ended).exists());
    for name in &stays {
        assert!(dir.join(name).join("program").exists(), "{name}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
