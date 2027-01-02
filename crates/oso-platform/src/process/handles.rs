//! Whether a program handles the signal by which the system tells it of its terminal's new size (ADR 0371).
//!
//! Must not depend on: `control` or `text`, or why it is asked.
//!
//! macOS breaks off a system call of a program that is traced, such as a read, at any signal that the program has no handler
//! for, also at one that it would ignore. So who changes the size of a debugged program's terminal looks here first.

use std::io;

/// The size of the system's record of a process, `struct kinfo_proc` of `<sys/sysctl.h>`, which is part of its binary
/// interface: another size is another system, and nothing is read from it.
#[cfg(target_os = "macos")]
const RECORD: usize = 648;
/// Where `kp_proc.p_pid` and `kp_proc.p_sigcatch` stand in it (`struct extern_proc` of `<sys/proc.h>`).
#[cfg(target_os = "macos")]
const PID: usize = 40;
#[cfg(target_os = "macos")]
const CAUGHT: usize = 236;

/// Whether the process `id` of this user has a handler for `SIGWINCH` now. macOS alone is asked.
///
/// # Errors
///
/// If there is no such process, or the system does not say.
#[cfg(target_os = "macos")]
pub fn handles_size_change(id: u32) -> io::Result<bool> {
    let pid = libc::c_int::try_from(id).map_err(io::Error::other)?;
    let mut name = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut record = [0u8; RECORD];
    let mut size = RECORD;
    // SAFETY: `sysctl` reads the four numbers of `name`, writes at most `size` bytes into `record`, which is that long, and
    // how many it wrote into `size`. All three live across the call. Nothing is set: the new value is null and its size 0.
    let done = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            4,
            record.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    let word = |at: usize| {
        let bytes = record[at..at + 4].first_chunk::<4>();
        u32::from_ne_bytes(*bytes.unwrap_or(&[0; 4]))
    };
    if size != RECORD || word(PID) != id {
        return Err(io::ErrorKind::NotFound.into());
    }
    Ok(word(CAUGHT) & (1 << (libc::SIGWINCH - 1)) != 0)
}

/// Not asked elsewhere.
///
/// # Errors
///
/// Always.
#[cfg(not(target_os = "macos"))]
pub fn handles_size_change(_: u32) -> io::Result<bool> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::ffi::OsString;

    use super::*;
    use crate::process::{Executable, Sink, Source, Spawn, spawn};

    #[test]
    fn a_handler_is_seen_once_it_is_there_and_no_process_is_an_error() {
        use std::io::{Read, Write};

        let sh = Executable::absolute("/bin/sh").unwrap();
        let script = "echo a; read line; trap 'echo told' WINCH; echo b; read line; trap '' WINCH; echo c; read line";
        let args = ["-c", script].map(OsString::from);
        let mut child = spawn(&Spawn {
            executable: &sh,
            args: &args,
            cwd: None,
            project: None,
            inherit: &[],
            set: &[],
            stdin: Source::Piped,
            stdout: Sink::Piped,
            stderr: Sink::Null,
            own_process_group: false,
            own_session: false,
            terminal: None,
            pass_fd: None,
            args_logged: true,
        })
        .unwrap();
        let (mut asks, mut says) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        // None, then one, and one that ignores it has none either.
        for expected in [false, true, false] {
            says.read_exact(&mut [0; 2]).unwrap();
            assert_eq!(handles_size_change(child.id()).unwrap(), expected);
            asks.write_all(b"\n").unwrap();
        }
        let id = child.id();
        child.wait().unwrap();
        assert!(handles_size_change(id).is_err());
    }
}
