//! Linux's sandbox from the inside (ADR 0251): for each thing it must stop, a child of this test
//! enters it and tries that one thing. The child reports by its exit code, as it can no longer
//! write to its standard output, and a call off the list ends it with `SIGSYS`. One child each,
//! as entering cannot be undone and a refused call may end the process.
//!
//! Must not depend on: anything but the crate's public items.

#![cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]

use std::os::unix::process::ExitStatusExt;

/// Set in the child that [`each_thing_the_sandbox_stops_is_refused_or_ends_the_process`]
/// starts, which runs [`sandboxed_child`] alone: what it tries.
const CHILD: &str = "OSO_SANDBOX_TEST_CHILD";

/// The child's exit code when what it tried was refused with an error, or, for `kept`, when
/// it worked.
const REFUSED: i32 = 0;
/// Its exit code when what it tried went through.
const WENT_THROUGH: i32 = 10;

/// How a child ended.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    /// Its exit code.
    Code(i32),
    /// Ended by the filter.
    Killed,
}

/// What each child tries, and how it may end: refused with an error, or ended by the filter.
const TRIES: &[(&str, &[Ended])] = &[
    ("read-path", &[Ended::Code(REFUSED)]),
    ("make-path", &[Ended::Code(REFUSED)]),
    ("stat-path", &[Ended::Code(REFUSED)]),
    ("inet-socket", &[Ended::Killed]),
    ("unix-socket", &[Ended::Killed]),
    ("spawn", &[Ended::Code(REFUSED), Ended::Killed]),
    ("exec-memory", &[Ended::Killed]),
    ("exec-protect", &[Ended::Killed]),
    ("write-stdout", &[Ended::Killed]),
    ("unlisted", &[Ended::Killed]),
    ("kept", &[Ended::Code(REFUSED)]),
];

#[test]
fn each_thing_the_sandbox_stops_is_refused_or_ends_the_process() {
    const { assert!(oso_platform::sandbox::SUPPORTED) };
    for (what, may) in TRIES {
        let ended = run_child(what);
        assert!(
            may.contains(&ended),
            "{what}: {ended:?}, not one of {may:?}"
        );
    }
}

/// Runs [`sandboxed_child`] in a child that tries `what`; how it ended.
fn run_child(what: &str) -> Ended {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let test = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
    let mut child = spawn(&Spawn {
        executable: &test,
        args: &[
            "sandboxed_child".into(),
            "--exact".into(),
            "--ignored".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Null,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[(CHILD, std::ffi::OsStr::new(what))],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let status = child.wait().unwrap();
    match (status.code(), status.signal()) {
        (Some(code), _) => Ended::Code(code),
        (None, Some(libc::SIGSYS)) => Ended::Killed,
        _ => panic!("{what}: ended otherwise, {status:?}"),
    }
}

/// What the child runs: it readies what it tries, enters the sandbox, tries it, and ends with
/// its exit code, never returning to the test harness, which writes to standard output.
#[test]
#[ignore = "run only as the child of each_thing_the_sandbox_stops_is_refused_or_ends_the_process"]
fn sandboxed_child() {
    use std::io::{Read, Write};
    let Ok(what) = std::env::var(CHILD) else {
        return;
    };
    let path = std::env::temp_dir().join(format!("oso-sandbox-{}", std::process::id()));
    std::fs::write(&path, b"before").unwrap();
    let made = std::env::temp_dir().join(format!("oso-sandbox-new-{}", std::process::id()));
    // A descriptor opened before, with bytes waiting.
    let (mut reader, mut writer) = std::io::pipe().unwrap();
    writer.write_all(b"kept").unwrap();
    drop(writer);
    // Each case's work is ready before entering, so nothing but the call tried comes after.
    let mut tried = || match what.as_str() {
        "read-path" => std::fs::read(&path).is_ok(),
        "make-path" => std::fs::write(&made, b"x").is_ok(),
        "stat-path" => std::fs::metadata(&path).is_ok(),
        // SAFETY: `socket` takes plain integers and touches no memory.
        "inet-socket" => (unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) }) >= 0,
        // SAFETY: as above.
        "unix-socket" => (unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) }) >= 0,
        "spawn" => spawns(),
        "exec-memory" => map(libc::PROT_READ | libc::PROT_EXEC).is_some(),
        "exec-protect" => {
            let Some(page) = map(libc::PROT_READ) else {
                return false;
            };
            // SAFETY: `page` is a page this child mapped, still mapped.
            unsafe { libc::mprotect(page, 4096, libc::PROT_READ | libc::PROT_EXEC) == 0 }
        }
        // SAFETY: `write` reads two bytes from a static string.
        "write-stdout" => (unsafe { libc::write(1, b"x\n".as_ptr().cast(), 2) }) == 2,
        // SAFETY: `getuid` takes nothing and always succeeds where it runs.
        "unlisted" => (unsafe { libc::getuid() }) != u32::MAX,
        "kept" => {
            let mut kept = String::new();
            // Here 0 means it worked: false when the read gave what was written before.
            let read = reader.read_to_string(&mut kept).is_ok() && kept == "kept";
            !read
        }
        _ => true,
    };
    oso_platform::sandbox::enter(oso_platform::sandbox::Profile::PureComputation).unwrap();
    let went = tried();
    let code = if went { WENT_THROUGH } else { REFUSED };
    // SAFETY: `_exit` ends the process at once, as `exit_group`; nothing after runs.
    unsafe { libc::_exit(code) }
}

/// A page mapped with `protection`, if the system mapped it.
fn map(protection: libc::c_int) -> Option<*mut libc::c_void> {
    // SAFETY: a new anonymous mapping chosen by the system; it touches no existing memory.
    let page = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            4096,
            protection,
            libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
            -1,
            0,
        )
    };
    (page != libc::MAP_FAILED).then_some(page)
}

/// Whether `/bin/true` starts and ends.
fn spawns() -> bool {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let Ok(tool) = Executable::absolute("/bin/true") else {
        return false;
    };
    spawn(&Spawn {
        executable: &tool,
        args: &[],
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
        args_logged: false,
    })
    .and_then(|mut child| child.wait())
    .is_ok()
}
