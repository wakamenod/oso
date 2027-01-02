//! Starting a terminal's child on macOS by a fork, through the standard library (ADR 0137), and its last step if it is to be
//! halted before its first instruction, for a debugger that attaches to it (ADR 0371): in place of `exec`, the child
//! becomes its program by a `posix_spawn` that leaves it so.
//!
//! Must not depend on: `control` or `text`, or what the child runs.
//!
//! - A halted child keeps its number, and all else that `exec` keeps: its terminal, directory, limits, groups and file mask. The
//!   hook before this one gave it its session and its signals, and marked every other descriptor close-on-exec.
//! - **The start returns once the child is the program,** as with `exec`: the library's pipe that reports a failure closes then.
//! - A debugger sets it going, and so does any `SIGCONT`. Any signal that ends a program ends it. Who starts it has to see
//!   to one of these.

use std::ffi::{CString, OsString, c_char};
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

use super::objects::Attributes;
use super::{Process, TERMINAL_SIGNALS, words};
use crate::process::pty::Slave;
use crate::process::{Child, Spawn, command};

/// Starts a child in a terminal on macOS by a fork, through the standard library, whose hook
/// makes `slave` its controlling terminal (ADR 0137). If the slave says so, the child is left halted.
pub(super) fn in_terminal(
    request: &Spawn<'_>,
    slave: &Slave,
    environment: &[(OsString, OsString)],
) -> io::Result<Child> {
    let mut command = command(request, environment);
    slave.run_in(&mut command, &TERMINAL_SIGNALS)?;
    if slave.halts() {
        halted_at_last(&mut command, words(request, environment)?)?;
    }
    // The standard library's `Child` holds no pipe here, and dropping it neither waits nor
    // kills: the process is waited for by its ID from now on.
    let pid = command.spawn()?.id();
    Ok(Child {
        stdin: None,
        stdout: None,
        stderr: None,
        process: Process {
            pid: libc::pid_t::try_from(pid)
                .map_err(|_| io::Error::other("a process ID out of range"))?,
            status: None,
            gone: false,
            group: true,
        },
    })
}

/// What the call in the child points to, made before the fork.
struct Words {
    program: CString,
    /// Null-ended lists of pointers into the strings beside them.
    args: Vec<*mut c_char>,
    variables: Vec<*mut c_char>,
    attributes: Attributes,
    _strings: [Vec<CString>; 2],
}

// SAFETY: every pointer is to what the value itself owns on the heap, which does not move with it, and nothing writes
// through any of them or changes the value once it is made, so it may be read from, and dropped on, any thread.
unsafe impl Send for Words {}
// SAFETY: as above.
unsafe impl Sync for Words {}

impl Words {
    fn new(program: CString, args: Vec<CString>, variables: Vec<CString>) -> io::Result<Self> {
        let mut attributes = Attributes::new()?;
        attributes.flags(libc::POSIX_SPAWN_SETEXEC | libc::POSIX_SPAWN_START_SUSPENDED)?;
        let pointers = |strings: &[CString]| {
            (strings.iter().map(|one| one.as_ptr().cast_mut()))
                .chain(std::iter::once(std::ptr::null_mut()))
                .collect()
        };
        Ok(Self {
            program,
            args: pointers(&args),
            variables: pointers(&variables),
            attributes,
            _strings: [args, variables],
        })
    }

    /// Becomes the program. Returns only if that failed, and why.
    fn becomes(&self) -> io::Error {
        #[expect(
            clippy::disallowed_methods,
            reason = "the last step of a terminal's child, in the process module (ADR 0010, ADR 0371)"
        )]
        // SAFETY: the program and every string that the lists point at are NUL-terminated and, like the lists, which end
        // with a null pointer, and the attributes, which their constructor set up, belong to `self`, which outlives the
        // call. With `POSIX_SPAWN_SETEXEC` the system starts no other process: it replaces this one, or returns an error,
        // and the null pointer for a process ID is not written to.
        let error = unsafe {
            libc::posix_spawn(
                std::ptr::null_mut(),
                self.program.as_ptr(),
                std::ptr::null(),
                self.attributes.as_ptr(),
                self.args.as_ptr(),
                self.variables.as_ptr(),
            )
        };
        io::Error::from_raw_os_error(error)
    }
}

/// Has the child of `command` end its hooks by becoming `words`, its own program, arguments and variables, halted. Nothing
/// may be added to `command` after this.
fn halted_at_last(
    command: &mut Command,
    (program, args, variables): (CString, Vec<CString>, Vec<CString>),
) -> io::Result<()> {
    let words = Words::new(program, args, variables)?;
    #[expect(
        clippy::disallowed_methods,
        reason = "the terminal's child-side hook on macOS, in the process module (ADR 0120, ADR 0371)"
    )]
    // SAFETY: the hook runs in the child between `fork` and `exec`, after the one that set the terminal up. It makes one
    // system call through libSystem's `posix_spawn`, which with these attributes and no file actions allocates nothing and
    // takes no lock, on what was made before the fork; an OS error is a number, which allocates nothing either.
    unsafe {
        command.pre_exec(move || Err(words.becomes()));
    }
    Ok(())
}
