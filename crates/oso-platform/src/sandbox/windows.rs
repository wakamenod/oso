//! Windows' sandbox, checked from the inside (ADR 0251): a process cannot shut itself into an
//! AppContainer, so `process::spawn_sandboxed` starts the view helper in one, and the helper
//! checks here that it is in it before it reads a byte of a file. Each check reads what the
//! system says of this process, independently of what the spawn meant to set.
//!
//! Must not depend on: any other module; it only asks the system.
//!
//! - **The token:** an AppContainer's, less privileged (LPAC), with no capability.
//! - **The job:** this process is in one, which has one active process, ends it when oso's
//!   handle closes or on an unhandled exception, limits its memory, and has every UI
//!   restriction.
//! - **The mitigations:** no dynamic code, no win32k system calls, no image from a remote path
//!   or with a low label, strict handle checks, extension points off, and no child process.
//!   The policies' sizes come from the bindings. Their flags are bit fields, which the bindings
//!   leave out, so each bit is written here from `winnt.h`. A wrong bit fails closed: the
//!   helper reads it as off and stops.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    GetTokenInformation, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TokenCapabilities,
    TokenIsAppContainer, TokenIsLessPrivilegedAppContainer,
};
use windows_sys::Win32::System::JobObjects::{
    IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, QueryInformationJobObject,
};
use windows_sys::Win32::System::SystemServices::{
    PROCESS_MITIGATION_CHILD_PROCESS_POLICY, PROCESS_MITIGATION_DYNAMIC_CODE_POLICY,
    PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY, PROCESS_MITIGATION_IMAGE_LOAD_POLICY,
    PROCESS_MITIGATION_STRICT_HANDLE_CHECK_POLICY, PROCESS_MITIGATION_SYSTEM_CALL_DISABLE_POLICY,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessMitigationPolicy, OpenProcessToken, PROCESS_MITIGATION_POLICY,
    ProcessChildProcessPolicy, ProcessDynamicCodePolicy, ProcessExtensionPointDisablePolicy,
    ProcessImageLoadPolicy, ProcessStrictHandleCheckPolicy, ProcessSystemCallDisablePolicy,
};

/// Every UI restriction the helper's job must have.
const UI_LIMITS: u32 = JOB_OBJECT_UILIMIT_HANDLES
    | JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_EXITWINDOWS;

/// The limits the helper's job must have.
const JOB_LIMITS: u32 = JOB_OBJECT_LIMIT_ACTIVE_PROCESS
    | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
    | JOB_OBJECT_LIMIT_PROCESS_MEMORY;

/// One mitigation: its name, its policy, the size of the policy's structure, and the bit of
/// its flags that says it is on, from `winnt.h`.
pub(super) struct Mitigation {
    pub(super) name: &'static str,
    policy: PROCESS_MITIGATION_POLICY,
    size: usize,
    bit: u32,
}

/// Every mitigation the helper must have. In `winnt.h` each policy's flags start with these
/// bits: `ProhibitDynamicCode`, `DisallowWin32kSystemCalls`, `NoRemoteImages` then
/// `NoLowMandatoryLabelImages`, `RaiseExceptionOnInvalidHandleReference`,
/// `DisableExtensionPoints` and `NoChildProcessCreation`.
pub(super) const MITIGATIONS: [Mitigation; 7] = [
    Mitigation {
        name: "no dynamic code",
        policy: ProcessDynamicCodePolicy,
        size: size_of::<PROCESS_MITIGATION_DYNAMIC_CODE_POLICY>(),
        bit: 1 << 0,
    },
    Mitigation {
        name: "no win32k system calls",
        policy: ProcessSystemCallDisablePolicy,
        size: size_of::<PROCESS_MITIGATION_SYSTEM_CALL_DISABLE_POLICY>(),
        bit: 1 << 0,
    },
    Mitigation {
        name: "no image from a remote path",
        policy: ProcessImageLoadPolicy,
        size: size_of::<PROCESS_MITIGATION_IMAGE_LOAD_POLICY>(),
        bit: 1 << 0,
    },
    Mitigation {
        name: "no image with a low label",
        policy: ProcessImageLoadPolicy,
        size: size_of::<PROCESS_MITIGATION_IMAGE_LOAD_POLICY>(),
        bit: 1 << 1,
    },
    Mitigation {
        name: "strict handle checks",
        policy: ProcessStrictHandleCheckPolicy,
        size: size_of::<PROCESS_MITIGATION_STRICT_HANDLE_CHECK_POLICY>(),
        bit: 1 << 0,
    },
    Mitigation {
        name: "no extension points",
        policy: ProcessExtensionPointDisablePolicy,
        size: size_of::<PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY>(),
        bit: 1 << 0,
    },
    Mitigation {
        name: "no child process",
        policy: ProcessChildProcessPolicy,
        size: size_of::<PROCESS_MITIGATION_CHILD_PROCESS_POLICY>(),
        bit: 1 << 0,
    },
];

/// Each check, by name, and whether this process passes it. A check that could not be read
/// fails.
pub(super) fn checks() -> Vec<(&'static str, bool)> {
    let token = token().ok();
    let flag = |class| token.as_ref().is_some_and(|token| token_flag(token, class));
    let limits =
        job_info::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(JobObjectExtendedLimitInformation);
    let ui = job_info::<JOBOBJECT_BASIC_UI_RESTRICTIONS>(JobObjectBasicUIRestrictions);
    let mut checks = vec![
        ("an AppContainer", flag(TokenIsAppContainer)),
        (
            "less privileged (LPAC)",
            flag(TokenIsLessPrivilegedAppContainer),
        ),
        (
            "no capability",
            token
                .as_ref()
                .is_some_and(|token| capabilities(token) == Some(0)),
        ),
        ("in a job", in_job()),
        (
            "the job's limits",
            limits.is_some_and(|limits| {
                let basic = limits.BasicLimitInformation;
                basic.LimitFlags & JOB_LIMITS == JOB_LIMITS
                    && basic.ActiveProcessLimit == 1
                    && limits.ProcessMemoryLimit > 0
            }),
        ),
        (
            "every UI restriction",
            ui.is_some_and(|ui| ui.UIRestrictionsClass & UI_LIMITS == UI_LIMITS),
        ),
    ];
    checks.extend(
        MITIGATIONS
            .iter()
            .map(|mitigation| (mitigation.name, is_on(mitigation))),
    );
    checks
}

/// This process's token, opened to be asked about.
fn token() -> io::Result<OwnedHandle> {
    let mut raw: HANDLE = std::ptr::null_mut();
    // SAFETY: the current process's pseudo handle is always valid, and `raw` is a local the
    // call writes.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut raw) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `OpenProcessToken` just opened `raw` for this caller.
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// Whether the token says yes to `class`, one of its four-byte flags.
fn token_flag(token: &OwnedHandle, class: TOKEN_INFORMATION_CLASS) -> bool {
    let (mut flag, mut size) = (0u32, 0u32);
    // SAFETY: the token is open, and the call writes at most four bytes into `flag`, a local.
    let done = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            class,
            (&raw mut flag).cast(),
            4,
            &raw mut size,
        )
    };
    done != 0 && flag != 0
}

/// How many capabilities the token has, if it says.
fn capabilities(token: &OwnedHandle) -> Option<u32> {
    let mut size = 0u32;
    // SAFETY: with no buffer the call only writes the size it needs into `size`, a local.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenCapabilities,
            std::ptr::null_mut(),
            0,
            &raw mut size,
        )
    };
    // Words, so the groups' pointers are aligned; at least the count.
    let words = usize::try_from(size).ok()?.div_ceil(8).max(1);
    let mut buffer = vec![0u64; words];
    let len = u32::try_from(words * 8).ok()?;
    // SAFETY: the token is open, and the call writes at most `len` bytes into `buffer`.
    let done = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenCapabilities,
            buffer.as_mut_ptr().cast(),
            len,
            &raw mut size,
        )
    };
    if done == 0 {
        return None;
    }
    // `TOKEN_GROUPS` starts with its count, four bytes, at the start of the first word.
    let [a, b, c, d, ..] = buffer[0].to_ne_bytes();
    Some(u32::from_ne_bytes([a, b, c, d]))
}

/// Whether this process is in a job.
fn in_job() -> bool {
    let mut is = 0;
    // SAFETY: the current process's pseudo handle is always valid; no job is named, so any
    // counts, and `is` is a local the call writes.
    let done = unsafe { IsProcessInJob(GetCurrentProcess(), std::ptr::null_mut(), &raw mut is) };
    done != 0 && is != 0
}

/// What this process's own job says of `class`, a structure of plain integers `T`.
fn job_info<T: Default>(class: JOBOBJECTINFOCLASS) -> Option<T> {
    let mut info = T::default();
    let size = u32::try_from(size_of::<T>()).ok()?;
    // SAFETY: no job handle names this process's own job; `info` is the structure `class`
    // gives, `size` bytes long, and a local.
    let done = unsafe {
        QueryInformationJobObject(
            std::ptr::null_mut(),
            class,
            (&raw mut info).cast(),
            size,
            std::ptr::null_mut(),
        )
    };
    (done != 0).then_some(info)
}

/// Whether `mitigation` is on for this process.
pub(super) fn is_on(mitigation: &Mitigation) -> bool {
    // Every policy here is one four-byte union of flags.
    if mitigation.size != size_of::<u32>() {
        return false;
    }
    let mut flags = 0u32;
    // SAFETY: the current process's pseudo handle is always valid, and the call writes the
    // policy, `size` bytes, into `flags`, a local of that size.
    let done = unsafe {
        GetProcessMitigationPolicy(
            GetCurrentProcess(),
            mitigation.policy,
            (&raw mut flags).cast(),
            mitigation.size,
        )
    };
    done != 0 && flags & mitigation.bit != 0
}

/// Fails unless every check passes, naming those that did not.
pub(super) fn enter() -> io::Result<()> {
    let failed: Vec<&str> = checks()
        .into_iter()
        .filter(|(_, passed)| !passed)
        .map(|(name, _)| name)
        .collect();
    if failed.is_empty() {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("not in the view helper's sandbox: {}", failed.join(", ")),
    ))
}

#[cfg(test)]
mod tests {
    use super::{MITIGATIONS, checks, is_on};

    /// Outside the sandbox, as this test runs, each mitigation and the AppContainer read as
    /// off, so their checks do not pass by reading nothing. Inside, the stand-in in
    /// `tests/sandbox_windows.rs` reads each one as on.
    #[test]
    fn outside_the_sandbox_the_mitigations_and_the_container_read_as_off() {
        for mitigation in &MITIGATIONS {
            assert!(!is_on(mitigation), "{} reads as on", mitigation.name);
        }
        let all = checks();
        assert!(all.contains(&("an AppContainer", false)), "{all:?}");
        assert!(super::enter().is_err());
    }

    /// Each policy's structure is one four-byte union of flags, as `is_on` reads it, and each
    /// bit is one of the first two, where `winnt.h` puts what is checked.
    #[test]
    fn each_mitigation_is_one_low_bit_of_a_four_byte_policy() {
        for mitigation in &MITIGATIONS {
            assert_eq!(mitigation.size, 4, "{}", mitigation.name);
            assert!(
                [1, 2].contains(&mitigation.bit),
                "{}: {:#x}",
                mitigation.name,
                mitigation.bit
            );
        }
    }
}
