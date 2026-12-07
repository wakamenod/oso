//! Starting the view helper inside its sandbox on Windows (ADR 0251): a Windows process cannot
//! shut itself into an AppContainer, so oso starts it there.
//!
//! Must not depend on: `control` or `text`, or what the child runs.
//!
//! - **The AppContainer** `oso.view-helper` (`container`), with no capability, less privileged
//!   (LPAC): it opts out of `ALL APPLICATION PACKAGES`, so only what grants its own SID, or
//!   every restricted app package, opens for it.
//! - **The handle list:** the child inherits its two pipe ends, as its standard input and
//!   output, and the null device as its standard error, and nothing else. They are inheritable
//!   only from just before the process is made until their copies here close just after.
//! - **The mitigations:** no win32k system calls, no dynamic code, no image from a remote path
//!   or with a low label, strict handle checks, and extension points off. The child may start
//!   no process.
//! - **The job,** which the process is put in while suspended, before it runs: one active
//!   process, killed when oso's handle to the job closes, as when the [`Child`] is dropped;
//!   death on an unhandled exception; every UI restriction; and its memory limited.
//! - Its environment is `spawn`'s allowlist and `LOCALAPPDATA`, logged as `spawn` logs it:
//!   Windows points an AppContainer's `LOCALAPPDATA` and `TEMP` into the container's own folder,
//!   and refuses to start one whose environment lacks them. It runs in oso's current directory.
//! - **No console.** It starts detached: a console would need a `conhost.exe`, which Windows
//!   starts as the child's own child as it loads, and the sandbox lets it start none, so the
//!   child would die as it loads (`STATUS_DLL_INIT_FAILED`). Its standard handles are the pipes.
//! - Each step's error names the step, as no other trace of a failed start is left.
//! - **Starts at once.** Each viewer's thread starts its own helper, and two oso processes may
//!   start theirs, so the first starts can race to make the profile: Windows then fails one
//!   making it (`E_UNEXPECTED`) and refuses to start a process in it before it is whole
//!   (`ERROR_FILE_NOT_FOUND`). Each of those two steps is tried again a few times, over
//!   [`WAITS`] in all, and its error then says how many tries it took. No lock is taken: oso
//!   has no `static` to keep one in.

mod container;

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::time::Duration;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::SECURITY_CAPABILITIES;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
    PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess,
    UpdateProcThreadAttribute,
};
use windows_sys::Win32::System::WindowsProgramming::{
    PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT, PROCESS_CREATION_CHILD_PROCESS_RESTRICTED,
};

use super::other::{Process, windows};
use super::{Child, Executable, SPAWN_MARKER};
use crate::helper_pipe::{self, ChildEnds, Parent};

// `PROCESS_CREATION_MITIGATION_POLICY_*_ALWAYS_ON` from `winbase.h`, which `windows-sys` does
// not have: each policy is two bits, and 1 is "always on". The helper checks each one through
// the system's own structures and stops if one is off, so a wrong value here fails closed.
const STRICT_HANDLE_CHECKS: u64 = 1 << 24;
const WIN32K_SYSTEM_CALL_DISABLE: u64 = 1 << 28;
const EXTENSION_POINT_DISABLE: u64 = 1 << 32;
const PROHIBIT_DYNAMIC_CODE: u64 = 1 << 36;
const IMAGE_LOAD_NO_REMOTE: u64 = 1 << 52;
const IMAGE_LOAD_NO_LOW_LABEL: u64 = 1 << 56;

/// Every mitigation the helper starts with.
const MITIGATIONS: u64 = STRICT_HANDLE_CHECKS
    | WIN32K_SYSTEM_CALL_DISABLE
    | EXTENSION_POINT_DISABLE
    | PROHIBIT_DYNAMIC_CODE
    | IMAGE_LOAD_NO_REMOTE
    | IMAGE_LOAD_NO_LOW_LABEL;

/// Every UI restriction a job has.
const UI_LIMITS: u32 = JOB_OBJECT_UILIMIT_HANDLES
    | JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_EXITWINDOWS;

/// A process to start inside the view helper's sandbox.
#[derive(Debug, Clone, Copy)]
pub struct SandboxedSpawn<'a> {
    pub executable: &'a Executable,
    /// oso's own arguments, logged.
    pub args: &'a [OsString],
    /// The most memory the process may hold, in bytes: past it, its allocations fail.
    pub memory_limit: usize,
}

/// A process started inside the view helper's sandbox, and oso's ends of its pipes. Dropping
/// the child ends the process.
#[derive(Debug)]
pub struct Sandboxed {
    pub child: Child,
    pub pipe: Parent,
}

/// The waits before each further try of a step that another start may still be racing
/// (`E_UNEXPECTED` making the profile, `ERROR_FILE_NOT_FOUND` starting in it): 750 ms in all.
const WAITS: [Duration; 4] = [
    Duration::from_millis(50),
    Duration::from_millis(100),
    Duration::from_millis(200),
    Duration::from_millis(400),
];

/// `HRESULT` `E_UNEXPECTED`, which `CreateAppContainerProfile` gives a start that raced another
/// making the profile.
const UNEXPECTED: i32 = 0x8000_FFFF_u32 as i32;

/// Starts `request`'s executable inside the view helper's sandbox. The first time, it makes the
/// AppContainer's profile and lets it read and run the executable (`container`). It reads the
/// file system, starts a process and may wait up to [`WAITS`] for another start, so it never
/// runs on the UI thread.
///
/// # Errors
///
/// If any part of the sandbox cannot be made, or the process cannot start in it; nothing then
/// runs.
pub fn spawn_sandboxed(request: &SandboxedSpawn<'_>) -> io::Result<Sandboxed> {
    let program = request.executable.path();
    let sid = retried(container::profile, |error| {
        error.raw_os_error() == Some(UNEXPECTED)
    })
    .map_err(at("the AppContainer's profile"))?;
    container::grant(program, &sid).map_err(at("the executable's ACE"))?;
    let environment = super::allowed_env(std::env::vars_os(), &["LOCALAPPDATA"]);
    log::info!(
        "{SPAWN_MARKER}: {} {:?} in the view helper's sandbox with {:?}",
        program.display(),
        request.args,
        environment.iter().map(|(name, _)| name).collect::<Vec<_>>(),
    );
    let job = job(request.memory_limit).map_err(at("the job"))?;
    let (pipe, ends) = helper_pipe::pair().map_err(at("the pipes"))?;
    let null = (OpenOptions::new().write(true).open("NUL")).map_err(at("the null device"))?;
    let started = retried(
        || start(request, &environment, &sid, &ends, &null),
        |error| racing_start(error, program),
    )?;
    drop((ends, null));
    let process = put_in_job(started, &job).map_err(at("putting it in the job"))?;
    let id = process.id;
    Ok(Sandboxed {
        child: Child {
            stdin: None,
            stdout: None,
            stderr: None,
            process: Process::Sandboxed(windows::Sandboxed {
                process: process.process,
                id,
                job,
                status: None,
            }),
        },
        pipe,
    })
}

/// Runs `step`, and again after each of [`WAITS`] while it fails as `racing` says another start
/// would make it fail; the last error says how many tries it took.
fn retried<T>(
    mut step: impl FnMut() -> io::Result<T>,
    racing: impl Fn(&io::Error) -> bool,
) -> io::Result<T> {
    let mut waits = WAITS.iter();
    loop {
        match step() {
            Err(error) if racing(&error) => match waits.next() {
                Some(wait) => std::thread::sleep(*wait),
                None => {
                    let tries = WAITS.len() + 1;
                    let said = format!("{error}, after {tries} tries");
                    return Err(io::Error::new(error.kind(), said));
                }
            },
            done => return done,
        }
    }
}

/// Whether `error`, from starting `program`, may be a start that found the profile not yet
/// whole: not found, while `program` itself is there. A missing executable fails at once.
fn racing_start(error: &io::Error, program: &Path) -> bool {
    error.kind() == io::ErrorKind::NotFound && program.is_file()
}

/// What turns an error into one that names `step`.
fn at(step: &'static str) -> impl Fn(io::Error) -> io::Error {
    move |error| io::Error::new(error.kind(), format!("{step}: {error}"))
}

/// A process made suspended, with its first thread.
struct Started {
    process: OwnedHandle,
    thread: OwnedHandle,
    id: u32,
}

/// Puts `started` in `job` and lets it run; ends it if either fails.
fn put_in_job(started: Started, job: &OwnedHandle) -> io::Result<Started> {
    let (job, process) = (job.as_raw_handle(), started.process.as_raw_handle());
    // SAFETY: both handles are open, and the process has not run yet.
    let mut done = unsafe { AssignProcessToJobObject(job, process) } != 0;
    // SAFETY: the thread's handle is open; `ResumeThread` returns `u32::MAX` on failure.
    done = done && unsafe { ResumeThread(started.thread.as_raw_handle()) } != u32::MAX;
    if !done {
        let error = io::Error::last_os_error();
        // SAFETY: the process's handle is open; it is ended before it ever runs outside the job.
        unsafe { TerminateProcess(started.process.as_raw_handle(), 1) };
        return Err(error);
    }
    Ok(started)
}

/// Makes the process, suspended, with the attribute list of the sandbox.
fn start(
    request: &SandboxedSpawn<'_>,
    environment: &[(OsString, OsString)],
    sid: &container::Sid,
    ends: &ChildEnds,
    null: &File,
) -> io::Result<Started> {
    // What the attribute list points at, which must outlive it.
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: sid.as_ptr(),
        Capabilities: std::ptr::null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let handles: [HANDLE; 3] = [
        ends.stdin.as_raw_handle(),
        ends.stdout.as_raw_handle(),
        null.as_raw_handle(),
    ];
    let mitigations = MITIGATIONS;
    let children = PROCESS_CREATION_CHILD_PROCESS_RESTRICTED;
    let packages = PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT;
    let mut attributes = Attributes::new(5).map_err(at("the attribute list"))?;
    // SAFETY: each value is a local above, which outlives `attributes`, of the type the
    // attribute takes.
    unsafe {
        attributes.set(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
            &raw const capabilities,
        )?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &raw const handles)?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
            &raw const mitigations,
        )?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_CHILD_PROCESS_POLICY,
            &raw const children,
        )?;
        attributes.set(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
            &raw const packages,
        )?;
    }
    // SAFETY: a structure of integers and pointers, for which zero is a valid value.
    let mut info: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    info.StartupInfo.cb =
        u32::try_from(size_of::<STARTUPINFOEXW>()).map_err(|_| io::ErrorKind::InvalidInput)?;
    info.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    (
        info.StartupInfo.hStdInput,
        info.StartupInfo.hStdOutput,
        info.StartupInfo.hStdError,
    ) = (handles[0], handles[1], handles[2]);
    info.lpAttributeList = attributes.list();
    for handle in [
        ends.stdin.as_handle(),
        ends.stdout.as_handle(),
        null.as_handle(),
    ] {
        helper_pipe::set_inheritable(handle, true).map_err(at("an inherited handle"))?;
    }
    create(request, environment, &info)
}

/// Calls `CreateProcessW` with `info`, its attribute list set, suspended.
fn create(
    request: &SandboxedSpawn<'_>,
    environment: &[(OsString, OsString)],
    info: &STARTUPINFOEXW,
) -> io::Result<Started> {
    let program = wide(request.executable.path().as_os_str())?;
    let mut line = command_line(request.executable.path(), request.args)?;
    let block = environment_block(environment)?;
    // SAFETY: a structure of handles and integers, for which zero is a valid value.
    let mut made: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the strings are NUL-terminated and outlive the call, `line` is writable as the
    // call asks, the environment block ends in two NULs, `info` and its list outlive the call,
    // and `made` is a local the call writes. Only the listed handles are inherited.
    let created = unsafe {
        CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_UNICODE_ENVIRONMENT
                | DETACHED_PROCESS,
            block.as_ptr().cast(),
            std::ptr::null(),
            &raw const info.StartupInfo,
            &raw mut made,
        )
    };
    if created == 0 {
        return Err(at("CreateProcessW")(io::Error::last_os_error()));
    }
    // SAFETY: `CreateProcessW` made both handles for this caller, owned by nothing else.
    Ok(unsafe {
        Started {
            process: OwnedHandle::from_raw_handle(made.hProcess),
            thread: OwnedHandle::from_raw_handle(made.hThread),
            id: made.dwProcessId,
        }
    })
}

/// A job that holds one process: it ends that process once closed, or on an unhandled
/// exception, gives it no UI, and limits its memory to `memory_limit` bytes.
fn job(memory_limit: usize) -> io::Result<OwnedHandle> {
    // SAFETY: no name and default security; the call returns a new handle or null.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `CreateJobObjectW` just made `raw` for this caller.
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    // SAFETY: a structure of integers, for which zero is a valid value.
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = memory_limit;
    set_job(&job, JobObjectExtendedLimitInformation, &limits)?;
    let ui = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: UI_LIMITS,
    };
    set_job(&job, JobObjectBasicUIRestrictions, &ui)?;
    Ok(job)
}

/// Sets `job`'s information of `class` to `value`.
fn set_job<T>(job: &OwnedHandle, class: JOBOBJECTINFOCLASS, value: &T) -> io::Result<()> {
    let size = u32::try_from(size_of::<T>()).map_err(|_| io::ErrorKind::InvalidInput)?;
    // SAFETY: `job` is open, and `value` is the structure `class` takes, `size` bytes long.
    if unsafe {
        SetInformationJobObject(job.as_raw_handle(), class, (&raw const *value).cast(), size)
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A process's attribute list, deleted when dropped.
struct Attributes {
    /// Its memory, in words, as the list holds pointers.
    memory: Vec<usize>,
}

impl Attributes {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: with no list, the call only writes the size one needs into `size`, and fails.
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), count, 0, &raw mut size) };
        let mut memory = vec![0usize; size.div_ceil(size_of::<usize>())];
        // SAFETY: `memory` holds at least `size` bytes, aligned for the pointers it will hold.
        if unsafe {
            InitializeProcThreadAttributeList(memory.as_mut_ptr().cast(), count, 0, &raw mut size)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { memory })
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.memory.as_mut_ptr().cast()
    }

    /// Sets `attribute` to the value at `value`.
    ///
    /// # Safety
    ///
    /// `value` must be of the type `attribute` takes, and outlive the list.
    unsafe fn set<T>(&mut self, attribute: u32, value: *const T) -> io::Result<()> {
        let list = self.list();
        // SAFETY: the list was initialised for this many attributes; the caller promises the
        // value's type and life.
        let done = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                attribute as usize,
                value.cast(),
                size_of::<T>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        if done == 0 {
            let error = io::Error::last_os_error();
            let step = format!("attribute {attribute:#x}");
            return Err(io::Error::new(error.kind(), format!("{step}: {error}")));
        }
        Ok(())
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        let list = self.list();
        // SAFETY: the list was initialised in `new` and is deleted once, here.
        unsafe { DeleteProcThreadAttributeList(list) };
    }
}

/// `text` as a NUL-terminated wide string. Refused if it holds a NUL.
pub(super) fn wide(text: &OsStr) -> io::Result<Vec<u16>> {
    let mut wide: Vec<u16> = text.encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a NUL in a string for the system",
        ));
    }
    wide.push(0);
    Ok(wide)
}

/// The command line: the program in quotes, then each argument quoted as the C runtime reads
/// it back, NUL-terminated.
fn command_line(program: &Path, args: &[OsString]) -> io::Result<Vec<u16>> {
    let program = wide(program.as_os_str())?;
    if program.contains(&u16::from(b'"')) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a quote in the program's path",
        ));
    }
    let mut line = vec![u16::from(b'"')];
    line.extend_from_slice(&program[..program.len() - 1]);
    line.push(u16::from(b'"'));
    for arg in args {
        line.push(u16::from(b' '));
        push_quoted(&mut line, &wide(arg)?);
    }
    line.push(0);
    Ok(line)
}

/// Appends `arg`, NUL-terminated, quoted so that the C runtime reads it back as it is.
fn push_quoted(line: &mut Vec<u16>, arg: &[u16]) {
    let arg = &arg[..arg.len() - 1];
    let [quote, backslash] = [u16::from(b'"'), u16::from(b'\\')];
    let plain = !arg.is_empty()
        && !arg.iter().any(|&c| {
            c == quote || c == u16::from(b' ') || c == u16::from(b'\t') || c == u16::from(b'\n')
        });
    if plain {
        line.extend_from_slice(arg);
        return;
    }
    line.push(quote);
    let mut backslashes = 0;
    for &c in arg {
        if c == backslash {
            backslashes += 1;
            continue;
        }
        let doubled = if c == quote {
            backslashes * 2 + 1
        } else {
            backslashes
        };
        line.extend(std::iter::repeat_n(backslash, doubled));
        line.push(c);
        backslashes = 0;
    }
    line.extend(std::iter::repeat_n(backslash, backslashes * 2));
    line.push(quote);
}

/// The environment as `CreateProcessW` takes it: `NAME=value` strings, sorted by name without
/// case, each NUL-terminated, and one more NUL. The last of a name wins.
fn environment_block(environment: &[(OsString, OsString)]) -> io::Result<Vec<u16>> {
    let mut sorted = BTreeMap::new();
    for (name, value) in environment {
        let key: Vec<u16> = name
            .encode_wide()
            .map(|c| if (97..=122).contains(&c) { c - 32 } else { c })
            .collect();
        sorted.insert(key, (name, value));
    }
    let mut block = Vec::new();
    for (name, value) in sorted.values() {
        let mut pair = name.to_os_string();
        pair.push("=");
        pair.push(value);
        block.extend(wide(&pair)?);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    Ok(block)
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use std::io;

    use super::{command_line, environment_block, racing_start, retried};

    #[test]
    fn a_missing_executable_is_not_tried_again() {
        let not_found = || io::Error::from(io::ErrorKind::NotFound);
        let here = std::env::current_exe().unwrap();
        let missing = here.with_file_name("oso-no-such-helper.exe");
        assert!(racing_start(&not_found(), &here));
        assert!(!racing_start(&not_found(), &missing));
        assert!(!racing_start(
            &io::Error::from(io::ErrorKind::PermissionDenied),
            &here
        ));
        let mut tries = 0;
        let started = std::time::Instant::now();
        let failed = retried::<()>(
            || {
                tries += 1;
                Err(not_found())
            },
            |error| racing_start(error, &missing),
        );
        assert_eq!(
            (tries, failed.unwrap_err().kind()),
            (1, io::ErrorKind::NotFound)
        );
        assert!(started.elapsed() < std::time::Duration::from_millis(50));
    }

    fn line(args: &[&str]) -> String {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        let wide =
            command_line(std::path::Path::new(r"C:\oso\oso-view-helper.exe"), &args).unwrap();
        String::from_utf16(&wide[..wide.len() - 1]).unwrap()
    }

    #[test]
    fn arguments_are_quoted_as_the_c_runtime_reads_them() {
        assert_eq!(line(&[]), r#""C:\oso\oso-view-helper.exe""#);
        assert_eq!(line(&["pdf"]), r#""C:\oso\oso-view-helper.exe" pdf"#);
        assert_eq!(
            line(&["a b", ""]),
            r#""C:\oso\oso-view-helper.exe" "a b" """#
        );
        assert_eq!(
            line(&[r#"say "hi""#]),
            r#""C:\oso\oso-view-helper.exe" "say \"hi\"""#
        );
        assert_eq!(
            line(&[r"dir\ x\"]),
            r#""C:\oso\oso-view-helper.exe" "dir\ x\\""#
        );
        assert!(command_line(std::path::Path::new("a\"b"), &[]).is_err());
    }

    #[test]
    fn the_environment_is_sorted_without_case_and_ends_in_two_nuls() {
        let pairs = |list: &[(&str, &str)]| -> Vec<(OsString, OsString)> {
            list.iter().map(|(n, v)| (n.into(), v.into())).collect()
        };
        let block = environment_block(&pairs(&[
            ("temp", "t"),
            ("SystemRoot", "C:\\Windows"),
            ("TEMP", "u"),
        ]))
        .unwrap();
        let text = String::from_utf16(&block).unwrap();
        assert_eq!(text, "SystemRoot=C:\\Windows\0TEMP=u\0\0");
        assert_eq!(environment_block(&[]).unwrap(), [0, 0]);
    }
}
