//! Starting a child where oso does not start it by hand: Windows, through the standard
//! library's `Command` (ADR 0137). There is no terminal (ConPTY is later, ADR 0120) and no
//! descriptor to pass, so no value of either reaches it. A process `sandboxed` started by hand
//! is here too, so that a [`Child`] waits for it and ends it the same way (ADR 0251).
//!
//! Must not depend on: `control` or `text`, or what the child runs.

use std::ffi::OsString;
use std::io;
use std::process::ExitStatus;

use super::{Child, Spawn};

/// A process the standard library started, its pipes taken out into [`Child`], or one
/// `sandboxed` started inside the helper's sandbox.
#[derive(Debug)]
pub(super) enum Process {
    Std(std::process::Child),
    #[cfg(windows)]
    Sandboxed(windows::Sandboxed),
}

/// Starts the child `request` asks for, with exactly the variables of `environment`, the last
/// of a name winning.
pub(super) fn start(
    request: &Spawn<'_>,
    environment: &[(OsString, OsString)],
) -> io::Result<Child> {
    if let Some(slave) = request.terminal {
        slave.never();
    }
    if let Some(passed) = request.pass_fd {
        match passed.never {}
    }
    let mut child = super::command(request, environment)
        .stdin(request.stdin)
        .stdout(request.stdout)
        .stderr(request.stderr)
        .spawn()?;
    Ok(Child {
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
        process: Process::Std(child),
    })
}

impl Process {
    pub(super) fn id(&self) -> u32 {
        match self {
            Self::Std(child) => child.id(),
            #[cfg(windows)]
            Self::Sandboxed(child) => child.id,
        }
    }

    pub(super) fn wait(&mut self) -> io::Result<ExitStatus> {
        match self {
            Self::Std(child) => child.wait(),
            #[cfg(windows)]
            Self::Sandboxed(child) => child.wait(),
        }
    }

    pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        match self {
            Self::Std(child) => child.try_wait(),
            #[cfg(windows)]
            Self::Sandboxed(child) => child.try_wait(),
        }
    }

    /// The handle keeps the process's ID its own until it is dropped, so a look reaps
    /// nothing that matters.
    pub(super) fn exited(&mut self) -> io::Result<bool> {
        Ok(self.try_wait()?.is_some())
    }

    /// Its private bytes, which Task Manager shows as its memory, on Windows; no other system
    /// but macOS and Linux, which `unix` asks, is asked.
    pub(super) fn footprint(&self) -> io::Result<u64> {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsHandle;
            windows::footprint(self.as_handle())
        }
        #[cfg(not(windows))]
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn kill(&mut self) -> io::Result<()> {
        match self {
            Self::Std(child) => child.kill(),
            #[cfg(windows)]
            Self::Sandboxed(child) => child.kill(),
        }
    }

    /// Windows has neither `SIGINT`, `SIGTERM` nor a group here: the process alone ends at
    /// once.
    pub(super) fn signal(&mut self, _: super::Signal, _: bool) -> io::Result<()> {
        self.kill()
    }
}

#[cfg(windows)]
impl std::os::windows::io::AsHandle for Process {
    fn as_handle(&self) -> std::os::windows::io::BorrowedHandle<'_> {
        match self {
            Self::Std(child) => child.as_handle(),
            Self::Sandboxed(child) => child.process.as_handle(),
        }
    }
}

/// A process started by hand, and the job that holds it.
#[cfg(windows)]
pub(super) mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle};
    use std::os::windows::process::ExitStatusExt;
    use std::process::ExitStatus;

    use windows_sys::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, INFINITE, TerminateProcess, WaitForSingleObject,
    };

    /// A process `sandboxed` started. Dropping it closes the job, which ends the process.
    #[derive(Debug)]
    pub(in crate::process) struct Sandboxed {
        pub(in crate::process) process: OwnedHandle,
        pub(in crate::process) id: u32,
        /// Kept open for as long as the process may run: the job ends it once closed.
        #[expect(dead_code, reason = "held for its closing, which ends the process")]
        pub(in crate::process) job: OwnedHandle,
        /// How it ended, once waited for.
        pub(in crate::process) status: Option<ExitStatus>,
    }

    impl Sandboxed {
        pub(super) fn wait(&mut self) -> io::Result<ExitStatus> {
            if let Some(status) = self.status {
                return Ok(status);
            }
            self.ended(INFINITE)?
                .ok_or_else(|| io::Error::other("the process did not end"))
        }

        pub(super) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
            if self.status.is_some() {
                return Ok(self.status);
            }
            self.ended(0)
        }

        /// How it ended, waiting at most `millis`; none if it still runs.
        fn ended(&mut self, millis: u32) -> io::Result<Option<ExitStatus>> {
            // SAFETY: the process's handle is open for as long as `self` lives.
            match unsafe { WaitForSingleObject(self.process.as_raw_handle(), millis) } {
                WAIT_OBJECT_0 => {}
                WAIT_TIMEOUT => return Ok(None),
                _ => return Err(io::Error::last_os_error()),
            }
            let mut code = 0u32;
            // SAFETY: as above; `code` is a local the call writes.
            if unsafe { GetExitCodeProcess(self.process.as_raw_handle(), &raw mut code) } == 0 {
                return Err(io::Error::last_os_error());
            }
            let status = ExitStatus::from_raw(code);
            self.status = Some(status);
            Ok(Some(status))
        }

        /// Ends it at once, unless it has ended.
        pub(super) fn kill(&mut self) -> io::Result<()> {
            if self.try_wait()?.is_some() {
                return Ok(());
            }
            // SAFETY: the process's handle is open for as long as `self` lives.
            if unsafe { TerminateProcess(self.process.as_raw_handle(), 1) } == 0 {
                // It may have ended in between, which is what was asked.
                if self.try_wait()?.is_none() {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        }
    }

    /// The private bytes of the process `handle` names.
    pub(super) fn footprint(handle: BorrowedHandle<'_>) -> io::Result<u64> {
        // SAFETY: a structure of plain integers, for which zero is a valid value.
        let mut counters: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
        let size = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS_EX>())
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        counters.cb = size;
        // SAFETY: `handle` is open for as long as it is borrowed, and the call writes at most
        // `size` bytes into `counters`, whose extended form starts with the plain one.
        let done = unsafe {
            K32GetProcessMemoryInfo(
                handle.as_raw_handle(),
                (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
                size,
            )
        };
        if done == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(counters.PrivateUsage as u64)
    }
}
