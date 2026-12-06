//! The sandbox from the inside (ADR 0231): a child of this test enters it, then tries to read a
//! file, make one, connect to the loopback address and start a process, which must all fail,
//! while a descriptor it opened before still works. In a child, as entering cannot be undone:
//! one for each profile. The PDF helper's may read the system's fonts, and nothing else more
//! (step 5).
//!
//! Must not depend on: anything but the crate's public items.

#![cfg(target_os = "macos")]

/// Set in the child that [`a_sandboxed_process_opens_no_file_no_socket_and_no_process`]
/// starts, which runs [`sandboxed_child`] alone: the profile it enters, `pure` or `fonts`.
const CHILD: &str = "OSO_SANDBOX_TEST_CHILD";

/// A system font, which only the fonts profile may read.
const FONT: &str = "/System/Library/Fonts/Helvetica.ttc";

/// Enters each sandbox in a child of its own, as it cannot be undone, and reads what the
/// child could still do.
#[test]
fn a_sandboxed_process_opens_no_file_no_socket_and_no_process() {
    for profile in ["pure", "fonts"] {
        let text = run_child(profile);
        assert!(text.contains("sandboxed: all refused"), "{profile}: {text}");
    }
}

/// Runs [`sandboxed_child`] in a child that enters `profile`; what it printed.
fn run_child(profile: &str) -> String {
    use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
    let test = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
    let child = spawn(&Spawn {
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
        stdout: Sink::Piped,
        stderr: Sink::Piped,
        own_process_group: false,
        own_session: false,
        set: &[(CHILD, std::ffi::OsStr::new(profile))],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let out = child.wait_with_output().unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        out.status.success(),
        "the child in {profile} failed: {text}"
    );
    text
}

/// What the child runs: it opens a file, makes one, connects to a local port and starts a
/// process before and after entering, and fails if anything after went through.
#[test]
#[ignore = "run only as the child of a_sandboxed_process_opens_no_file_no_socket_and_no_process"]
fn sandboxed_child() {
    use std::io::Write;

    use oso_platform::sandbox::Profile;
    let profile = match std::env::var(CHILD).as_deref() {
        Ok("pure") => Profile::PureComputation,
        Ok("fonts") => Profile::Fonts,
        _ => return,
    };
    // A file of its own, made before: neither profile reads it after.
    let own = std::env::temp_dir().join(format!("oso-sandbox-own-{}", std::process::id()));
    std::fs::write(&own, b"own").unwrap();
    let reads_own = || std::fs::read(&own).is_ok();
    let reads_font = || std::fs::File::open(FONT).is_ok();
    let scratch = std::env::temp_dir().join(format!("oso-sandbox-{}", std::process::id()));
    let reads = || std::fs::read("/etc/hosts").is_ok();
    let writes = || std::fs::write(&scratch, b"x").is_ok();
    let starts = || {
        use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
        let Ok(sh) = Executable::absolute("/bin/sh") else {
            return false;
        };
        spawn(&Spawn {
            executable: &sh,
            args: &["-c".into(), "exit 0".into()],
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
        .and_then(|mut child| child.wait())
        .is_ok()
    };
    assert!(
        reads() && reads_own() && reads_font() && writes() && connects() && starts(),
        "all work before"
    );
    let _ = std::fs::remove_file(&scratch);
    // A descriptor opened before stays usable.
    let (mut reader, mut writer) = std::io::pipe().unwrap();
    oso_platform::sandbox::enter(profile).unwrap();
    assert!(!reads(), "a file was read");
    assert!(!reads_own(), "its own file was read");
    assert_eq!(
        reads_font(),
        profile == Profile::Fonts,
        "only the fonts profile reads a font"
    );
    assert!(!writes(), "a file was made");
    assert!(!connects(), "a socket connected");
    assert!(!starts(), "a process started");
    writer.write_all(b"kept").unwrap();
    drop(writer);
    let mut kept = String::new();
    std::io::Read::read_to_string(&mut reader, &mut kept).unwrap();
    assert_eq!(kept, "kept");
    let _ = std::fs::remove_file(&own);
    std::io::stdout()
        .write_all(b"sandboxed: all refused\n")
        .unwrap();
}

/// Whether a TCP socket connects to port 9 on the loopback address, or is refused there by
/// the peer, rather than by the sandbox. Through `libc`: oso has no network code.
fn connects() -> bool {
    // SAFETY: `socket` takes plain integers and touches no memory.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return false;
    }
    let address = libc::sockaddr_in {
        sin_len: size_of::<libc::sockaddr_in>() as u8,
        sin_family: libc::AF_INET as libc::sa_family_t,
        sin_port: 9u16.to_be(),
        sin_addr: libc::in_addr {
            s_addr: u32::from_be_bytes([127, 0, 0, 1]).to_be(),
        },
        sin_zero: [0; 8],
    };
    // SAFETY: `address` is a whole `sockaddr_in` that outlives the call, and its length is
    // given; `fd` is the socket just made.
    let done = unsafe {
        libc::connect(
            fd,
            (&raw const address).cast(),
            size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    let error = std::io::Error::last_os_error();
    // SAFETY: `fd` is the socket made above, closed once.
    unsafe { libc::close(fd) };
    // Reaching the peer at all, refused or not, means the sandbox let it out.
    done == 0 || error.raw_os_error() == Some(libc::ECONNREFUSED)
}
