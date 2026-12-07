//! Linux's sandbox (ADR 0251): a seccomp allowlist over what the view helper does once it
//! holds its channel, its shared memory and each request's file. No path, no socket, no
//! process, no executable memory.
//!
//! Must not depend on: anything but `filter` and the system's calls.
//!
//! Every rule below has its reason. A rule is added only with one, and only if its call names
//! no path, makes no socket, starts nothing and maps no code.

use std::io;

use super::filter::{Action, Rule, program};

/// `AUDIT_ARCH_*` from `<linux/audit.h>`: the machine (`EM_*`), 64-bit, little-endian.
#[cfg(target_arch = "x86_64")]
const ARCH: u32 = 62 | 0x8000_0000 | 0x4000_0000;
#[cfg(target_arch = "aarch64")]
const ARCH: u32 = 183 | 0x8000_0000 | 0x4000_0000;

/// The helper's channel, descriptor 3, which it took first (ADR 0231).
const CHANNEL: u32 = 3;
/// Standard error, where a panic's message goes.
const STDERR: u32 = 2;

/// `PROT_EXEC`.
const EXEC: u32 = 0x4;

/// The `fcntl` commands it uses: `F_GETFD` and `F_SETFD` (close-on-exec), `F_GETFL` (the
/// channel's check), `F_DUPFD_CLOEXEC` (`try_clone`, as when the shared memory is checked).
const FCNTL: &[u32] = &[1, 2, 3, 1030];

/// A syscall's number as the filter compares it: they are small and positive.
fn number(n: libc::c_long) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A rule for syscall `n`.
fn rule(n: libc::c_long, action: Action) -> Rule {
    Rule {
        number: number(n),
        action,
    }
}

/// The rules, in the order the filter compares them: the most frequent first.
fn rules() -> Vec<Rule> {
    let mut rules = descriptors();
    rules.extend(memory());
    rules.extend(runtime());
    rules.extend(refused());
    rules
}

/// What it does with the descriptors it holds: the channel, the shared memory and a request's
/// file.
fn descriptors() -> Vec<Rule> {
    use Action::{Allow, AllowIf};
    let only = |values: &'static [u32]| AllowIf { index: 0, values };
    vec![
        // A request's file, read at offsets (`read_at`), from its start, and in a whole.
        rule(libc::SYS_pread64, Allow),
        rule(libc::SYS_read, Allow),
        rule(libc::SYS_readv, Allow),
        rule(libc::SYS_lseek, Allow),
        // Requests come over the channel with their file, and replies go back on it; only it.
        rule(libc::SYS_recvmsg, only(&[CHANNEL])),
        rule(libc::SYS_sendmsg, only(&[CHANNEL])),
        // The channel, and standard error for a panic's message; no other descriptor.
        rule(libc::SYS_write, only(&[STDERR, CHANNEL])),
        rule(libc::SYS_writev, only(&[STDERR, CHANNEL])),
        // A file's size, and the shared memory's, by its descriptor alone.
        rule(libc::SYS_fstat, Allow),
        // A request's file is closed once answered; a clone of the channel when dropped.
        rule(libc::SYS_close, Allow),
        rule(
            libc::SYS_fcntl,
            AllowIf {
                index: 1,
                values: FCNTL,
            },
        ),
    ]
}

/// Memory: the allocator's and the shared memory's mapping, never executable.
fn memory() -> Vec<Rule> {
    use Action::{Allow, AllowWithout};
    let not_exec = AllowWithout {
        index: 2,
        bits: EXEC,
    };
    vec![
        rule(libc::SYS_mmap, not_exec),
        rule(libc::SYS_mprotect, not_exec),
        rule(libc::SYS_munmap, Allow),
        rule(libc::SYS_mremap, Allow),
        rule(libc::SYS_madvise, Allow),
        rule(libc::SYS_brk, Allow),
    ]
}

/// The standard library's locks, time, signals and stacks, hash maps' keys, and ending.
fn runtime() -> Vec<Rule> {
    use Action::Allow;
    [
        libc::SYS_futex,
        libc::SYS_sched_yield,
        libc::SYS_clock_gettime,
        libc::SYS_nanosleep,
        libc::SYS_clock_nanosleep,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_restart_syscall,
        libc::SYS_getrandom,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ]
    .into_iter()
    .map(|n| rule(n, Allow))
    .collect()
}

/// Calls answered with an error and never run.
fn refused() -> Vec<Rule> {
    use Action::Error;
    let mut rules = vec![
        // A file's metadata through a path the filter cannot read. `ENOSYS` makes the standard
        // library ask `fstat` instead.
        rule(libc::SYS_statx, Error(err(libc::ENOSYS))),
        rule(libc::SYS_newfstatat, Error(err(libc::ENOSYS))),
        // Library code that tries a file and goes on without it.
        rule(libc::SYS_openat, Error(err(libc::EPERM))),
    ];
    #[cfg(target_arch = "x86_64")]
    rules.push(rule(libc::SYS_open, Error(err(libc::EPERM))));
    rules
}

/// An error number as the filter returns it.
fn err(errno: libc::c_int) -> u16 {
    u16::try_from(errno).unwrap_or(u16::MAX)
}

pub(super) fn enter() -> io::Result<()> {
    let program = program(ARCH, &rules());
    let filters: Vec<libc::sock_filter> = (program.iter())
        .map(|insn| libc::sock_filter {
            code: insn.code,
            jt: insn.jt,
            jf: insn.jf,
            k: insn.k,
        })
        .collect();
    let prog = libc::sock_fprog {
        len: u16::try_from(filters.len()).map_err(|_| io::ErrorKind::InvalidInput)?,
        filter: filters.as_ptr().cast_mut(),
    };
    // SAFETY: `prctl` with these options takes plain integers and touches no memory.
    if unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: as above; a process that cannot be dumped cannot be attached to by others.
    if unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `prog` points at `filters`, `len` instructions that outlive the call, which the
    // kernel copies; the flag makes every thread of the process take it, or none.
    let done = unsafe {
        libc::syscall(
            libc::SYS_seccomp,
            libc::SECCOMP_SET_MODE_FILTER,
            libc::SECCOMP_FILTER_FLAG_TSYNC,
            &raw const prog,
        )
    };
    match done {
        0 => Ok(()),
        // A thread that could not take it: its ID.
        n if n > 0 => Err(io::Error::other("a thread could not take the filter")),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::{ARCH, rules};

    #[test]
    fn every_syscall_has_one_rule_and_the_list_builds() {
        let rules = rules();
        let mut numbers: Vec<u32> = rules.iter().map(|rule| rule.number).collect();
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), rules.len());
        assert!(numbers.iter().all(|n| *n < 1024));
        assert!(super::program(ARCH, &rules).len() < 200);
    }
}
