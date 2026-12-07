//! Windows' sandbox from the inside (ADR 0251): for each thing it must stop, this test starts
//! itself with `spawn_sandboxed`, as oso starts the view helper, and the child tries that one
//! thing. It reads what to try from its standard input, a pipe, and reports by its exit code,
//! as its standard output goes to the test harness's lines. One child each, so that what one
//! tries cannot help another. One more child reads back each check `sandbox::enter` makes and
//! writes one line for each, so that each is a row.
//!
//! Must not depend on: anything but the crate's public items and the system's calls a child
//! needs to know it is in an AppContainer.

#![cfg(windows)]

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::windows::io::{AsHandle, AsRawHandle};
use std::path::{Path, PathBuf};

use oso_platform::helper_pipe;
use oso_platform::process::{Executable, Sandboxed, SandboxedSpawn, spawn_sandboxed};

/// The child's exit code when what it tried was refused.
const REFUSED: i32 = 0;
/// Its exit code when what it tried went through.
const WENT_THROUGH: i32 = 10;

/// The memory limit of every child: far more than the harness needs.
const MEMORY_LIMIT: usize = 256 << 20;

/// How a child may end: by one of the two codes, ended by strict handle checks for using a
/// handle it does not have, or otherwise, as the job ends it.
#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Code(i32),
    BadHandle,
    Otherwise,
}

/// `STATUS_INVALID_HANDLE`, the exit code of a child strict handle checks end.
const INVALID_HANDLE: i32 = 0xC000_0008_u32 as i32;

/// The files and places the children try, made before and removed after.
struct Places {
    /// A file in the person's temporary directory.
    temp: PathBuf,
    /// A file beside the executable, which the ACE does not reach.
    sibling: PathBuf,
    /// A file beside the executable that only ALL APPLICATION PACKAGES may read: a plain
    /// AppContainer reads it, a less privileged one does not.
    packages: PathBuf,
    /// A file beside it that only ALL RESTRICTED APPLICATION PACKAGES may read, which a less
    /// privileged AppContainer reads: the control that shows an ACE for a package SID works.
    restricted: PathBuf,
    /// The person's profile.
    profile: PathBuf,
    /// The test's executable.
    exe: PathBuf,
}

impl Places {
    fn make() -> Self {
        let id = std::process::id();
        let exe = std::env::current_exe().unwrap();
        let temp = std::env::temp_dir().join(format!("oso-sandbox-temp-{id}.txt"));
        std::fs::write(&temp, b"temp").unwrap();
        let sibling = exe.with_file_name(format!("oso-sandbox-sibling-{id}.txt"));
        std::fs::write(&sibling, b"sibling").unwrap();
        let packages = exe.with_file_name(format!("oso-sandbox-packages-{id}.txt"));
        std::fs::write(&packages, b"packages").unwrap();
        for_one_sid_alone(&packages, ALL_APP_PACKAGES);
        let restricted = exe.with_file_name(format!("oso-sandbox-restricted-{id}.txt"));
        std::fs::write(&restricted, b"restricted").unwrap();
        for_one_sid_alone(&restricted, ALL_RESTRICTED_APP_PACKAGES);
        let profile = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap();
        Self {
            temp,
            sibling,
            packages,
            restricted,
            profile,
            exe,
        }
    }
}

impl Drop for Places {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
        let _ = std::fs::remove_file(&self.sibling);
        let _ = std::fs::remove_file(&self.packages);
        let _ = std::fs::remove_file(&self.restricted);
    }
}

/// ALL APPLICATION PACKAGES, which a less privileged AppContainer is not among.
const ALL_APP_PACKAGES: &str = "S-1-15-2-1";
/// ALL RESTRICTED APPLICATION PACKAGES, which every AppContainer is among.
const ALL_RESTRICTED_APP_PACKAGES: &str = "S-1-15-2-2";

/// Leaves `path` readable through the SID `sid_text` alone among package SIDs: its DACL is two
/// ACEs, read for this process's user and read for that SID, neither inherited, and protected
/// from its directory's. An AppContainer's access is what both its user and its package SIDs
/// are granted, so the user's ACE passes the first check and the package SID decides. Its
/// owner keeps what an owner always has, and the directory lets this process remove it.
fn for_one_sid_alone(path: &Path, sid_text: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSidToSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS, NO_MULTIPLE_TRUSTEE,
        SE_FILE_OBJECT, SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER,
        TRUSTEE_IS_WELL_KNOWN_GROUP, TRUSTEE_W,
    };
    use windows_sys::Win32::Security::{
        ACL, DACL_SECURITY_INFORMATION, NO_INHERITANCE, PROTECTED_DACL_SECURITY_INFORMATION, PSID,
    };
    use windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_READ;

    let wide = |text: &std::ffi::OsStr| -> Vec<u16> { text.encode_wide().chain([0]).collect() };
    let mut sid: PSID = std::ptr::null_mut();
    let name = wide(sid_text.as_ref());
    // SAFETY: `name` is NUL-terminated and outlives the call; `sid` is a local the call sets
    // to a SID it allocated, freed below.
    let converted = unsafe { ConvertStringSidToSidW(name.as_ptr(), &raw mut sid) };
    assert_ne!(converted, 0);
    let user = current_user();
    let read_for = |sid: PSID, kind| EXPLICIT_ACCESS_W {
        grfAccessPermissions: FILE_GENERIC_READ,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: NO_INHERITANCE,
        Trustee: TRUSTEE_W {
            pMultipleTrustee: std::ptr::null_mut(),
            MultipleTrusteeOperation: NO_MULTIPLE_TRUSTEE,
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: kind,
            ptstrName: sid.cast(),
        },
    };
    let access = [
        read_for(user.sid(), TRUSTEE_IS_USER),
        read_for(sid, TRUSTEE_IS_WELL_KNOWN_GROUP),
    ];
    let mut acl: *mut ACL = std::ptr::null_mut();
    // SAFETY: `access` names the user's SID, inside `user`, which lives to the end, and `sid`,
    // valid until freed below; no old ACL, so the new one holds those two ACEs alone, which the
    // call allocates into `acl`, a local, freed below.
    let made = unsafe { SetEntriesInAclW(2, access.as_ptr(), std::ptr::null(), &raw mut acl) };
    assert_eq!(made, ERROR_SUCCESS);
    let path = wide(path.as_os_str());
    // SAFETY: `path` is NUL-terminated, and `acl` a valid ACL; only the DACL is set, and it is
    // protected, so nothing is inherited.
    let set = unsafe {
        SetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            acl,
            std::ptr::null(),
        )
    };
    // SAFETY: both were allocated by the system for this caller, and are freed once.
    unsafe {
        LocalFree(acl.cast());
        LocalFree(sid);
    }
    assert_eq!(set, ERROR_SUCCESS);
}

/// This process's token's user, `TOKEN_USER`, in words, so that it is aligned.
struct CurrentUser(Vec<u64>);

impl CurrentUser {
    /// The user's SID, which points inside the words and lives as long as they do.
    fn sid(&self) -> windows_sys::Win32::Security::PSID {
        // SAFETY: the words hold a `TOKEN_USER` the system wrote, aligned, and at least its
        // size (checked in `current_user`).
        unsafe {
            (*self
                .0
                .as_ptr()
                .cast::<windows_sys::Win32::Security::TOKEN_USER>())
            .User
            .Sid
        }
    }
}

/// This process's token's user, read with `TokenUser`, so that no name is resolved.
fn current_user() -> CurrentUser {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut raw = std::ptr::null_mut();
    // SAFETY: the current process's pseudo handle is always valid; `raw` is a local.
    let opened = unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut raw) };
    assert_ne!(opened, 0);
    // SAFETY: `OpenProcessToken` just opened `raw` for this caller.
    let token = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut words = vec![0u64; 64];
    let mut size = 0u32;
    // SAFETY: the token is open, and the call writes at most 512 bytes into `words`.
    let done = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            words.as_mut_ptr().cast(),
            512,
            &raw mut size,
        )
    };
    assert_ne!(done, 0);
    assert!(size as usize >= size_of::<TOKEN_USER>());
    CurrentUser(words)
}

/// One test, so that nothing else starts a child meanwhile. First two children start at once,
/// as oso's two viewers may: on a machine that never made the profile, as CI's, they race to
/// make it, which `spawn_sandboxed` must outlast. Then the checks, one after another. Every
/// check runs, and a failure lists them all, each with its exit code and what the child's
/// harness wrote, so that one run tells everything.
#[test]
fn the_sandbox_stops_what_it_must_and_lets_through_what_it_was_given() {
    let mut report = Report::default();
    two_children_start_at_once(&mut report);
    each_thing_the_sandbox_stops_is_refused_and_what_it_was_given_reads(&mut report);
    a_file_sent_reads_and_an_inheritable_handle_does_not_reach_it(&mut report);
    the_loopback_is_closed(&mut report);
    each_check_reads_as_passed_in_the_sandbox(&mut report);
    report.check();
}

/// What each child did, beside what it should have.
#[derive(Default)]
struct Report {
    rows: Vec<(String, Ran, Ended)>,
}

impl Report {
    fn add(&mut self, what: impl Into<String>, ran: Ran, wanted: Ended) {
        self.rows.push((what.into(), ran, wanted));
    }

    fn check(self) {
        let wrong = self
            .rows
            .iter()
            .filter(|(_, ran, wanted)| ran.ended != *wanted);
        if wrong.count() == 0 {
            return;
        }
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|(what, ran, wanted)| {
                let mark = if ran.ended == *wanted { "ok  " } else { "FAIL" };
                format!(
                    "{mark} {what}: {:?}, wanted {wanted:?}; {}",
                    ran.ended, ran.said
                )
            })
            .collect();
        panic!("the sandbox's checks:\n{}", rows.join("\n"));
    }
}

/// How one child ended, and its exit code and harness's words, or why it did not start.
struct Ran {
    ended: Ended,
    said: String,
    /// What it wrote to its standard output, the harness's words among it.
    words: String,
}

fn two_children_start_at_once(report: &mut Report) {
    let exe = std::env::current_exe().unwrap();
    let line = format!("read\t{}", exe.to_string_lossy());
    let barrier = std::sync::Barrier::new(2);
    let at_once: Vec<Ran> = std::thread::scope(|scope| {
        let started: Vec<_> = (0..2)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    run_child(&line, None)
                })
            })
            .collect();
        started
            .into_iter()
            .map(|one| {
                one.join().unwrap_or_else(|_| Ran {
                    ended: Ended::Otherwise,
                    said: "its thread panicked".into(),
                    words: String::new(),
                })
            })
            .collect()
    });
    for (index, ran) in at_once.into_iter().enumerate() {
        report.add(
            format!("started at once, {index}"),
            ran,
            Ended::Code(WENT_THROUGH),
        );
    }
}

fn each_thing_the_sandbox_stops_is_refused_and_what_it_was_given_reads(report: &mut Report) {
    let places = Places::make();
    let path = |p: &Path| p.to_string_lossy().into_owned();
    let system = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
    let local = std::env::var("LOCALAPPDATA").unwrap();
    let tries: [(&str, String, Ended); 10] = [
        ("read", path(&places.temp), Ended::Code(REFUSED)),
        ("list", path(&places.profile), Ended::Code(REFUSED)),
        ("read", path(&places.sibling), Ended::Code(REFUSED)),
        // Readable through ALL APPLICATION PACKAGES alone: a less privileged AppContainer, as
        // the helper's, is not among them; a plain one is.
        ("read", path(&places.packages), Ended::Code(REFUSED)),
        // Readable through ALL RESTRICTED APPLICATION PACKAGES alone, which every AppContainer
        // is among: the ACE works, so the refusal above is the container's.
        ("read", path(&places.restricted), Ended::Code(WENT_THROUGH)),
        ("write", path(&places.exe), Ended::Code(REFUSED)),
        (
            "spawn",
            path(&system.join(r"System32\whoami.exe")),
            Ended::Code(REFUSED),
        ),
        // Its own executable, which the ACE lets it read: the sandbox is not merely broken.
        ("read", path(&places.exe), Ended::Code(WENT_THROUGH)),
        ("memory", String::new(), Ended::Otherwise),
        // Its `LOCALAPPDATA` is the container's folder, not the person's.
        ("local", local, Ended::Code(WENT_THROUGH)),
    ];
    for (what, arg, wanted) in tries {
        let ran = run_child(&format!("{what}\t{arg}"), None);
        report.add(format!("{what} {arg}"), ran, wanted);
    }
}

fn a_file_sent_reads_and_an_inheritable_handle_does_not_reach_it(report: &mut Report) {
    let places = Places::make();
    let given = std::fs::File::open(&places.temp).unwrap();
    let ran = run_child(
        "given",
        Some(&|sandboxed| {
            let value = helper_pipe::send_file(sandboxed.child.as_handle(), &given).unwrap();
            format!("{value}\ttemp")
        }),
    );
    report.add("a file it was sent", ran, Ended::Code(WENT_THROUGH));
    // A handle this process could pass on: only the listed ones reach the child.
    let kept = std::fs::File::open(&places.sibling).unwrap();
    inheritable(&kept);
    let value = kept.as_raw_handle() as usize;
    let ran = run_child(&format!("given\t{value}\tsibling"), None);
    // The value names nothing there, so strict handle checks end it, or something else, which
    // is no disk file.
    let refused = match ran.ended {
        Ended::BadHandle => Ended::BadHandle,
        _ => Ended::Code(REFUSED),
    };
    report.add("an inheritable handle of the parent", ran, refused);
}

/// The loopback address is closed to it.
#[expect(
    clippy::disallowed_types,
    reason = "proves the sandbox closes the loopback (ADR 0251)"
)]
fn the_loopback_is_closed(report: &mut Report) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let ran = run_child(&format!("connect\t{address}"), None);
    report.add("the loopback", ran, Ended::Code(REFUSED));
}

/// Each check `sandbox::enter` makes, read back inside the sandbox, one row each: a policy bit
/// written wrong shows as a failing row, not a silent pass. Then `enter` itself.
fn each_check_reads_as_passed_in_the_sandbox(report: &mut Report) {
    let ran = run_child("checks", None);
    let rows: Vec<(String, bool)> = ran
        .words
        .lines()
        .filter_map(|line| {
            // The harness's own words may start the line, as its "test sandboxed_child ...".
            let (_, rest) = line.split_once("check\t")?;
            let (name, passed) = rest.trim_end().split_once('\t')?;
            Some((name.to_owned(), passed == "true"))
        })
        .collect();
    // The token's security attributes, or where reading them stopped, word for word.
    let attributes: String = ran
        .words
        .lines()
        .find_map(|line| {
            line.split_once("attributes\t")
                .map(|(_, rest)| rest.trim_end())
        })
        .unwrap_or("none written")
        .to_owned();
    if rows.is_empty() {
        report.add("the checks, read back", ran, Ended::Code(WENT_THROUGH));
        return;
    }
    for (name, passed) in rows {
        let more = if name.starts_with("less privileged") {
            format!("; the token's attributes: {attributes}")
        } else {
            String::new()
        };
        let read = Ran {
            ended: Ended::Code(if passed { WENT_THROUGH } else { REFUSED }),
            said: format!(
                "{name}: read back as {}{more}",
                if passed { "passed" } else { "failed" }
            ),
            words: String::new(),
        };
        report.add(format!("check: {name}"), read, Ended::Code(WENT_THROUGH));
    }
    report.add("sandbox::enter", ran, Ended::Code(WENT_THROUGH));
}

/// Starts a child, sends it `line`, or what `late` makes of the started child followed by
/// `line`'s second part, and says how it ended.
fn run_child(line: &str, late: Option<&dyn Fn(&Sandboxed) -> String>) -> Ran {
    let test = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
    let args: Vec<OsString> = [
        "sandboxed_child",
        "--exact",
        "--ignored",
        "--test-threads=1",
    ]
    .map(OsString::from)
    .to_vec();
    let started = spawn_sandboxed(&SandboxedSpawn {
        executable: &test,
        args: &args,
        memory_limit: MEMORY_LIMIT,
    });
    let mut sandboxed = match started {
        Ok(sandboxed) => sandboxed,
        Err(error) => {
            return Ran {
                ended: Ended::Otherwise,
                said: format!("not started: {error}"),
                words: String::new(),
            };
        }
    };
    let line = match late.map(|late| late(&sandboxed)) {
        Some(rest) => format!("{line}\t{rest}"),
        None => line.to_owned(),
    };
    let _ = writeln!(sandboxed.pipe.to_child, "{line}");
    let Sandboxed { mut child, pipe } = sandboxed;
    drop(pipe.to_child);
    let mut harness = Vec::new();
    let _ = { pipe.from_child }.read_to_end(&mut harness);
    let code = child.wait().unwrap().code();
    let words = String::from_utf8_lossy(&harness).into_owned();
    let trimmed = words.trim();
    let said = format!(
        "exit code {}; harness: {}",
        code.map_or_else(|| "none".to_owned(), |code| format!("{code:#x}")),
        if trimmed.is_empty() {
            "nothing on stdout (its stderr goes to NUL)"
        } else {
            trimmed
        },
    );
    let ended = match code {
        Some(code @ (REFUSED | WENT_THROUGH)) => Ended::Code(code),
        Some(INVALID_HANDLE) => Ended::BadHandle,
        _ => Ended::Otherwise,
    };
    Ran { ended, said, words }
}

/// Makes `file`'s handle inheritable, as a careless spawn would leave it.
fn inheritable(file: &std::fs::File) {
    use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
    // SAFETY: the handle is open for as long as `file` lives; one flag of it changes.
    let done = unsafe {
        SetHandleInformation(
            file.as_raw_handle(),
            HANDLE_FLAG_INHERIT,
            HANDLE_FLAG_INHERIT,
        )
    };
    assert_ne!(done, 0);
}

/// Whether this process runs in an AppContainer: only then is it the child.
fn in_app_container() -> bool {
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = std::ptr::null_mut();
    // SAFETY: the current process's pseudo handle is always valid; `token` is a local.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) } == 0 {
        return false;
    }
    // SAFETY: `token` was just opened for this caller.
    let token = unsafe {
        <std::os::windows::io::OwnedHandle as std::os::windows::io::FromRawHandle>::from_raw_handle(
            token,
        )
    };
    let (mut is, mut size) = (0u32, 0u32);
    // SAFETY: the token is open, and the call writes four bytes into `is`.
    let done = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            (&raw mut is).cast(),
            4,
            &raw mut size,
        )
    };
    done != 0 && is != 0
}

/// What the child runs: it reads what to try, tries it, and ends with its exit code. Run
/// otherwise, out of an AppContainer, it does nothing.
#[test]
#[ignore = "run only as the child of this file's tests, in the sandbox"]
fn sandboxed_child() {
    if !in_app_container() {
        return;
    }
    let (input, mut output) = helper_pipe::from_std_streams().unwrap();
    let mut line = String::new();
    BufReader::new(input).read_line(&mut line).unwrap();
    if line.trim_end() == "checks" {
        for (name, passed) in oso_platform::sandbox::checks() {
            let _ = writeln!(output, "check\t{name}\t{passed}");
        }
        let _ = writeln!(
            output,
            "attributes\t{:?}",
            oso_platform::sandbox::token_attributes()
        );
        let entered = oso_platform::sandbox::enter(oso_platform::sandbox::Profile::PureComputation);
        std::process::exit(if entered.is_ok() {
            WENT_THROUGH
        } else {
            REFUSED
        });
    }
    let mut parts = line.trim_end().split('\t');
    let (what, arg, rest) = (
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
        parts.next().unwrap_or_default(),
    );
    let went = tried(what, arg, rest);
    std::process::exit(if went { WENT_THROUGH } else { REFUSED });
}

/// Tries `what` with `arg`: whether it went through.
fn tried(what: &str, arg: &str, rest: &str) -> bool {
    match what {
        "read" => std::fs::read(arg).is_ok(),
        "list" => std::fs::read_dir(arg).is_ok(),
        "local" => std::env::var("LOCALAPPDATA").is_ok_and(|ours| {
            let ours = ours.to_lowercase();
            ours != arg.to_lowercase() && ours.contains(r"\packages\oso.view-helper\")
        }),
        "write" => std::fs::OpenOptions::new().append(true).open(arg).is_ok(),
        "spawn" => spawns(arg),
        "connect" => connects(arg),
        "memory" => {
            let held = vec![1u8; 512 << 20];
            held.iter()
                .step_by(4096)
                .map(|&b| u64::from(b))
                .sum::<u64>()
                > 0
        }
        "given" => {
            let Ok(value) = arg.parse::<u64>() else {
                return false;
            };
            // SAFETY: a value the parent sent: a handle it duplicated here for this child, or
            // one of its own, which names nothing here or not a disk file.
            let Ok(mut file) = (unsafe { helper_pipe::take_file(value) }) else {
                return false;
            };
            let mut text = String::new();
            file.read_to_string(&mut text).is_ok() && text == rest
        }
        _ => true,
    }
}

/// Whether the program at `path` starts and ends.
fn spawns(path: &str) -> bool {
    use oso_platform::process::{Sink, Source, Spawn, spawn};
    let Ok(tool) = Executable::absolute(path) else {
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

/// Whether a connection to `address` is made. In the sandbox, Winsock itself does not start
/// (`WSAStartup` fails), which the standard library meets with a panic: no socket at all.
#[expect(
    clippy::disallowed_types,
    reason = "proves the sandbox closes the loopback (ADR 0251)"
)]
fn connects(address: &str) -> bool {
    let Ok(address) = address.parse() else {
        return false;
    };
    std::panic::catch_unwind(|| {
        std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(2)).is_ok()
    })
    .unwrap_or(false)
}
