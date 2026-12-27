//! A process this one did not start, known by its ID and when it started: a native session's
//! `claude`, which the instance before started and handed over at `oso-restart` (ADR 0281).
//!
//! Must not depend on: `control` or `text`, or what the process runs.
//!
//! - This process cannot wait for it, so it can learn neither its status nor the moment it
//!   ends. Its ID may then be another process's: every look and every signal first checks that
//!   the process with that ID still started when it did ([`super::start_time`]).
//! - Between that check and the signal, the process may end and its ID be taken: the window
//!   is that of two system calls, as for a carried terminal's child (ADR 0121, ADR 0133).
//! - Its group is signalled only while the process that leads it is the one carried: once the
//!   leader has gone, its group's ID cannot be told from a later one.
//! - Never this process, never the first process, never every process.
//! - Which program it runs is read between two such checks, so that the answer is of no other process.
//! - Signals exist on Unix only; elsewhere a signal is [`io::ErrorKind::Unsupported`].

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use super::Signal;

/// A process this one did not start, by its ID and when it started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    pid: u32,
    started: SystemTime,
}

impl Carried {
    /// The process `pid`, which started at `started`, as [`super::start_time`] said of it.
    /// Nothing is checked until it is asked about or signalled.
    pub fn new(pid: u32, started: SystemTime) -> Self {
        Self { pid, started }
    }

    /// Its process ID, which may be another's once it has ended.
    pub fn id(&self) -> u32 {
        self.pid
    }

    /// When it started.
    pub fn started(&self) -> SystemTime {
        self.started
    }

    /// Whether it still runs: a process has its ID and started when it did.
    ///
    /// # Errors
    ///
    /// When the system does not say when the process with its ID started, as on a system
    /// [`super::start_time`] does not support: it may run.
    pub fn runs(&self) -> io::Result<bool> {
        Ok(super::start_time(self.pid)? == Some(self.started))
    }

    /// The program file it runs, as the system names it now: the name follows a rename, and a script's is its
    /// interpreter. The process is proven before and after the system is asked. Nothing is run or signalled.
    ///
    /// # Errors
    ///
    /// `NotFound` once it has ended, or where the system names no file; `Unsupported` but on macOS.
    pub fn program(&self) -> io::Result<PathBuf> {
        #[cfg(target_os = "macos")]
        {
            let gone = || io::Error::new(io::ErrorKind::NotFound, "the process has ended");
            if !self.runs()? {
                return Err(gone());
            }
            let pid = libc::c_int::try_from(self.pid).map_err(|_| gone())?;
            let program = super::running::program(pid);
            if !self.runs()? {
                return Err(gone());
            }
            program.ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::NotFound,
                    "the system does not name its program",
                )
            })
        }
        #[cfg(not(target_os = "macos"))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a process's program is read on macOS only",
        ))
    }

    /// The children it has now, each proven as it is listed: its start and its parent are read
    /// together, while this process is proven before and after. One whose own parent has ended is
    /// nobody's child any more and is not among them. None are named if macOS does not list them,
    /// which it does not tell apart. Nothing is signalled.
    ///
    /// # Errors
    ///
    /// `NotFound` once it has ended; `Unsupported` but on macOS; or why its own start cannot be read.
    pub fn children(&self) -> io::Result<Vec<Self>> {
        #[cfg(target_os = "macos")]
        {
            let gone = || io::Error::new(io::ErrorKind::NotFound, "the process has ended");
            if !self.runs()? {
                return Err(gone());
            }
            let found = super::children::of(self.pid)?;
            if !self.runs()? {
                return Err(gone());
            }
            Ok((found.into_iter())
                .map(|(pid, started)| Self::new(pid, started))
                .collect())
        }
        #[cfg(not(target_os = "macos"))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a process's children are read on macOS only",
        ))
    }

    /// Sends `signal` to it alone, if it still runs.
    ///
    /// # Errors
    ///
    /// `NotFound` once it has ended; `InvalidInput` for this process or the first one;
    /// `Unsupported` where there are no signals; or why the system did not send it.
    pub fn signal(&self, signal: Signal) -> io::Result<()> {
        self.send(signal, false)
    }

    /// Sends `signal` to the process group it leads, as one started in a session or group of
    /// its own does, so that what it started gets it too, unless that moved to a group of its
    /// own; only while it still runs.
    ///
    /// # Errors
    ///
    /// As [`Carried::signal`]; a process that leads no group says so as the system's error
    /// (`ESRCH`).
    pub fn signal_group(&self, signal: Signal) -> io::Result<()> {
        self.send(signal, true)
    }

    fn send(&self, signal: Signal, group: bool) -> io::Result<()> {
        if self.pid <= 1 || self.pid == std::process::id() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "this process and the first one are never signalled as carried",
            ));
        }
        if !self.runs()? {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the carried process has ended: its ID may be another's",
            ));
        }
        #[cfg(unix)]
        {
            let pid = libc::pid_t::try_from(self.pid)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "no such process ID"))?;
            super::signal::send(if group { -pid } else { pid }, signal)
        }
        #[cfg(not(unix))]
        {
            let _ = (signal, group);
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this system has no signals to send a carried process",
            ))
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::{Duration, Instant};

    use super::Carried;
    use crate::process::{Executable, Signal, Sink, Source, Spawn, spawn, start_time};

    /// A `sleep` in a session of its own, and when it started.
    fn sleeper() -> (crate::process::Child, Carried) {
        let mut child = spawn(&Spawn {
            executable: &Executable::from_path("sleep", None).unwrap(),
            args: &["30".into()],
            cwd: None,
            project: None,
            inherit: &[],
            stdin: Source::Closed,
            stdout: Sink::Null,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: true,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let pid = child.id();
        let started = start_time(pid).unwrap().unwrap_or_else(|| {
            let _ = child.kill();
            panic!("no start time for a running child")
        });
        (child, Carried::new(pid, started))
    }

    fn ended_within(child: &mut crate::process::Child, limit: Duration) -> bool {
        let deadline = Instant::now() + limit;
        while Instant::now() < deadline {
            if child.try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    #[test]
    fn a_carried_process_runs_and_is_signalled_until_it_ends() {
        let (mut child, carried) = sleeper();
        assert!(carried.runs().unwrap());
        carried.signal(Signal::Terminate).unwrap();
        assert!(ended_within(&mut child, Duration::from_secs(5)));
        assert!(!carried.runs().unwrap(), "reaped, it no longer runs");
        let refused = carried.signal(Signal::Kill).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::NotFound);
        let refused = carried.signal_group(Signal::Kill).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::NotFound);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn its_program_is_named_while_it_is_that_process() {
        let (mut child, carried) = sleeper();
        let sleep = Executable::from_path("sleep", None).unwrap();
        let named = carried.program().unwrap();
        assert_eq!(
            named.canonicalize().unwrap(),
            sleep.path().canonicalize().unwrap()
        );
        // The same number, of a process that started at another time.
        let other = Carried::new(carried.id(), carried.started() - Duration::from_secs(3600));
        assert_eq!(
            other.program().unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(
            carried.program().unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn its_children_are_listed_while_it_is_that_process() {
        let (mut child, carried) = sleeper();
        assert_eq!(carried.children().unwrap(), []);
        let this = std::process::id();
        let this = Carried::new(this, start_time(this).unwrap().unwrap());
        assert!(this.children().unwrap().contains(&carried));
        let other = Carried::new(this.id(), this.started() - Duration::from_secs(3600));
        let refused = other.children().unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::NotFound);
        child.kill().unwrap();
        child.wait().unwrap();
        let refused = carried.children().unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::NotFound);
        assert!(!this.children().unwrap().contains(&carried));
    }

    #[test]
    fn its_group_is_signalled_while_it_leads_it() {
        let (mut child, carried) = sleeper();
        carried.signal_group(Signal::Kill).unwrap();
        assert!(ended_within(&mut child, Duration::from_secs(5)));
    }

    #[test]
    fn a_group_is_known_by_its_leader_and_none_is_of_no_process() {
        use crate::process::start_and_group;
        let group_of = |pid| start_and_group(pid).map(|found| found.map(|(_, group)| group));
        let (mut child, carried) = sleeper();
        assert_eq!(group_of(carried.id()).unwrap(), Some(carried.id()));
        child.kill().unwrap();
        child.wait().unwrap();
        for pid in [carried.id(), 0, u32::MAX] {
            assert_eq!(group_of(pid).unwrap(), None, "{pid}");
        }
        assert_ne!(group_of(std::process::id()).unwrap(), None);
    }

    #[test]
    fn another_start_time_is_another_process() {
        let (mut child, carried) = sleeper();
        let other = Carried::new(carried.id(), carried.started() - Duration::from_secs(3600));
        assert!(!other.runs().unwrap());
        let refused = other.signal(Signal::Kill).unwrap_err();
        assert_eq!(refused.kind(), std::io::ErrorKind::NotFound);
        assert!(carried.runs().unwrap(), "the real one was not signalled");
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn this_process_and_the_first_are_never_signalled() {
        let now = std::time::SystemTime::now();
        for pid in [0, 1, std::process::id()] {
            let refused = Carried::new(pid, now)
                .signal(Signal::Terminate)
                .unwrap_err();
            assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput, "{pid}");
        }
    }
}
