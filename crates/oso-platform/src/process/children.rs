//! The children of a process, each with when it started (ADR 0360, step 6): an Xcode build's
//! helpers lead process groups of their own, so its group does not name them.
//!
//! Must not depend on: `pty`, `control` or what a process runs; it reads the process table and
//! signals nothing.

use std::io;
use std::time::SystemTime;

use super::started;

/// The most children listed of one process.
const MAX: usize = 4096;
/// `proc_listpids`' "those whose parent is", of `sys/proc_info.h`; `libc` does not name it.
const PROC_PPID_ONLY: u32 = 6;

/// The children the process with the ID `parent` has now, and when each started. That it is still
/// the process meant is the caller's to check, before and after.
///
/// The list gives numbers alone, and one can be another process's as it is looked at. So a child's
/// start and its parent are read together, and only one whose parent it still is counts.
///
/// A list macOS does not give reads as an empty one: `proc_listpids` answers 0 for both.
pub(super) fn of(parent: u32) -> io::Result<Vec<(u32, SystemTime)>> {
    let mut pids: Vec<libc::c_int> = vec![0; MAX];
    let bytes = libc::c_int::try_from(pids.len() * size_of::<libc::c_int>())
        .map_err(|_| io::Error::other("too many processes"))?;
    // SAFETY: `pids` is valid for `bytes` bytes, and the call writes at most that many.
    let written =
        unsafe { libc::proc_listpids(PROC_PPID_ONLY, parent, pids.as_mut_ptr().cast(), bytes) };
    let written = usize::try_from(written).unwrap_or(0);
    pids.truncate(written / size_of::<libc::c_int>());
    Ok((pids.into_iter())
        .filter_map(|pid| {
            let pid = u32::try_from(pid).ok().filter(|&pid| pid > 1)?;
            // One that ended meanwhile, or is not ours to read, is passed over.
            let (at, its) = started::with_parent(pid).ok()??;
            (its == parent).then_some((pid, at))
        })
        .collect())
}
