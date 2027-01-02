//! When a process started, and which process group it is in, by its process ID, so that a caller can tell the process a
//! record names from another that took its ID later (ADR 0121: the session registry's
//! liveness check).
//!
//! Must not depend on: `control` or `text`.
//!
//! - macOS: `proc_pidinfo` with `PROC_PIDTBSDINFO`, to the microsecond.
//! - Linux: `/proc/<pid>/stat`'s start time in clock ticks since boot, plus `/proc/stat`'s
//!   boot time, to the tick; the boot time is whole seconds, so it can be a second off.
//! - Elsewhere: nothing is known, which is an error: the process may run.
//!
//! No such process is `Ok(None)`; a process whose start the system does not say is an error, so
//! that a caller can count it as running.

use std::io;
use std::time::SystemTime;

/// When the process `pid` started, `None` if there is no such process, or an error if the
/// system does not say.
pub(super) fn of(pid: u32) -> io::Result<Option<SystemTime>> {
    Ok(with_group(pid)?.map(|(at, _)| at))
}

/// When the process `pid` started and the number of its process group, read together, so that
/// both are of one process; as [`of`].
pub(super) fn with_group(pid: u32) -> io::Result<Option<(SystemTime, u32)>> {
    imp::of(pid)
}

/// When the process `pid` started and the ID of its parent, read together; as [`of`].
#[cfg(target_os = "macos")]
pub(super) fn with_parent(pid: u32) -> io::Result<Option<(SystemTime, u32)>> {
    Ok(imp::read(pid)?.map(|(at, info)| (at, info.pbi_ppid)))
}

/// Whether the process `pid` is in its exit, from its first step until it is waited for or the
/// system says no more of it; as [`of`].
#[cfg(target_os = "macos")]
pub(super) fn in_its_exit(pid: u32) -> io::Result<Option<bool>> {
    /// `PROC_FLAG_INEXIT` of `sys/proc_info.h`, which `libc` does not name.
    const IN_EXIT: u32 = 4;
    Ok(imp::read(pid)?.map(|(_, info)| info.pbi_flags & IN_EXIT != 0))
}

/// Whether this process is in the foreground process group of its controlling terminal, and so has
/// its keyboard: false with no terminal, or where the system does not say.
#[cfg(target_os = "macos")]
pub(super) fn in_front() -> bool {
    let own = imp::read(std::process::id()).ok().flatten();
    // No terminal is device number -1.
    own.is_some_and(|(_, info)| info.e_tdev != u32::MAX && info.e_tpgid == info.pbi_pgid)
}

/// As on macOS, by `/proc/self/stat`.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(super) fn in_front() -> bool {
    std::fs::read_to_string("/proc/self/stat").is_ok_and(|stat| stat_in_front(&stat))
}

/// Not known elsewhere.
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
pub(super) fn in_front() -> bool {
    false
}

/// An error for a start time the system gave in a form that cannot be read.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "android"))]
fn unreadable(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

#[cfg(target_os = "macos")]
mod imp {
    use std::io;
    use std::time::{Duration, SystemTime};

    pub(super) fn of(pid: u32) -> io::Result<Option<(SystemTime, u32)>> {
        Ok(read(pid)?.map(|(at, info)| (at, info.pbi_pgid)))
    }

    /// When the process `pid` started, and what else its record says.
    pub(in crate::process) fn read(
        pid: u32,
    ) -> io::Result<Option<(SystemTime, libc::proc_bsdinfo)>> {
        // 0 names the kernel and no process may have a larger ID: no such process.
        let Some(pid) = libc::c_int::try_from(pid).ok().filter(|&pid| pid > 0) else {
            return Ok(None);
        };
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
        let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>())
            .map_err(|_| super::unreadable("proc_bsdinfo is too large"))?;
        // SAFETY: `info` is a local of `size` bytes that outlives the call, so the kernel
        // writes within it; it returns how many bytes it wrote.
        let written = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        if written <= 0 {
            let error = io::Error::last_os_error();
            return match error.raw_os_error() {
                Some(libc::ESRCH) => Ok(None),
                _ => Err(error),
            };
        }
        if written != size {
            return Err(super::unreadable(
                "proc_pidinfo gave part of the process's record",
            ));
        }
        // SAFETY: the kernel filled all `size` bytes of it, and `proc_bsdinfo` is plain data,
        // integers and arrays of `c_char`, for which any bytes are a valid value.
        let info = unsafe { info.assume_init() };
        let since = Duration::from_secs(info.pbi_start_tvsec)
            + Duration::from_micros(info.pbi_start_tvusec);
        SystemTime::UNIX_EPOCH
            .checked_add(since)
            .map(|at| Some((at, info)))
            .ok_or_else(|| super::unreadable("the start time is out of range"))
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod imp {
    use std::io;
    use std::time::{Duration, SystemTime};

    use super::unreadable;

    pub(super) fn of(pid: u32) -> io::Result<Option<(SystemTime, u32)>> {
        if pid == 0 {
            return Ok(None);
        }
        // A few hundred bytes each, so the reads are bounded; a process that is gone has no
        // directory.
        let stat = match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(stat) => stat,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let ticks = super::start_ticks(&stat).ok_or_else(|| unreadable("/proc/<pid>/stat"))?;
        let group = super::group(&stat).ok_or_else(|| unreadable("/proc/<pid>/stat"))?;
        let boot = std::fs::read_to_string("/proc/stat")?;
        let boot = super::boot_seconds(&boot).ok_or_else(|| unreadable("/proc/stat"))?;
        // SAFETY: `sysconf` reads a configuration value and touches no memory of ours.
        let per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
        let per_second = u64::try_from(per_second)
            .ok()
            .filter(|&n| n > 0)
            .ok_or_else(|| unreadable("the clock's ticks a second"))?;
        let since = Duration::from_secs(boot)
            + Duration::from_secs(ticks / per_second)
            + Duration::from_nanos((ticks % per_second) * 1_000_000_000 / per_second);
        SystemTime::UNIX_EPOCH
            .checked_add(since)
            .map(|at| Some((at, group)))
            .ok_or_else(|| unreadable("the start time is out of range"))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "android")))]
mod imp {
    use std::io;
    use std::time::SystemTime;

    pub(super) fn of(_pid: u32) -> io::Result<Option<(SystemTime, u32)>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "this system does not say when a process started",
        ))
    }
}

/// The start time in a `/proc/<pid>/stat` line, in clock ticks since boot: its 22nd field.
/// The name, the 2nd, is in parentheses and may hold spaces and parentheses itself, so the
/// count starts after the last `)`, at the 3rd.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn start_ticks(stat: &str) -> Option<u64> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(22 - 3)?.parse().ok()
}

/// The process group in a `/proc/<pid>/stat` line: its 5th field, as [`start_ticks`] counts.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn group(stat: &str) -> Option<u32> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(5 - 3)?.parse().ok()
}

/// Whether the process of a `/proc/<pid>/stat` line has a terminal, its 7th field, whose foreground
/// group, its 8th, is its own.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn stat_in_front(stat: &str) -> bool {
    let field = |n: usize| stat.rsplit_once(')')?.1.split_whitespace().nth(n - 3);
    let front = field(8).and_then(|front| front.parse().ok());
    field(7).is_some_and(|terminal| terminal != "0") && front.is_some() && front == group(stat)
}

/// The boot time in `/proc/stat`, in seconds since the epoch: its `btime` line.
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn boot_seconds(stat: &str) -> Option<u64> {
    stat.lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{boot_seconds, group, start_ticks, stat_in_front};

    #[test]
    fn reads_the_start_after_the_name_whatever_the_name_holds() {
        let stat = "42 (a) b (c) S 1 42 42 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 98765 \
                    1000 10 18446744073709551615";
        assert_eq!(start_ticks(stat), Some(98765));
        assert_eq!(group(stat), Some(42));
        assert_eq!(group("42 (gone"), None);
        assert_eq!(start_ticks("42 (gone"), None);
        assert_eq!(start_ticks("42 (short) S 1 2"), None);
    }

    #[test]
    fn a_process_is_in_front_only_in_its_terminals_foreground_group() {
        // The group, the session, the terminal, and the terminal's foreground group.
        assert!(stat_in_front("42 (a) b) S 1 42 40 34816 42 0 0"));
        assert!(!stat_in_front("42 (a) S 1 42 40 34816 41 0 0"), "behind");
        assert!(!stat_in_front("42 (a) S 1 42 42 0 -1 0 0"), "no terminal");
        assert!(!stat_in_front("42 (a) S 1 42"), "cut off");
    }

    #[test]
    fn reads_the_boot_time_line() {
        assert_eq!(
            boot_seconds("cpu 1 2 3\nintr 5\nbtime 1700000000\nprocesses 9\n"),
            Some(1_700_000_000)
        );
        assert_eq!(boot_seconds("cpu 1 2 3\n"), None);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn this_process_and_its_parent_started_in_the_past_and_no_process_did_not() {
        use super::of;
        use std::time::{Duration, SystemTime};

        let now = SystemTime::now();
        let ours = of(std::process::id()).unwrap().unwrap();
        assert!(
            ours <= now + Duration::from_secs(2),
            "{ours:?} after {now:?}"
        );
        let parent = of(std::os::unix::process::parent_id()).unwrap().unwrap();
        // Linux counts from a boot time in whole seconds.
        assert!(
            parent <= ours + Duration::from_secs(1),
            "the parent started after us"
        );
        assert_eq!(of(0).unwrap(), None);
        assert_eq!(of(u32::MAX).unwrap(), None);
        // Above any process ID either system gives.
        assert_eq!(of(i32::MAX.unsigned_abs()).unwrap(), None);
    }
}
