//! Going on as another program: `oso --wait` runs the plain editor where no oso takes its files
//! (ADR 0394), in this process's own terminal and as the same process, so that what waits for it
//! and the terminal's keys need nothing passed on.
//!
//! Must not depend on: which program it is, or why.
//!
//! - The environment stays whole, unlike a child's: the program is the one that whoever started
//!   this process would have started itself, and nothing of oso's was added.

use std::ffi::OsString;
use std::io;

use super::Executable;

impl Executable {
    /// Goes on as this program with `args`, in this process: on success it does not return.
    /// Only for a command-line tool that has started no thread and opened nothing.
    #[cfg(unix)]
    pub fn take_over(&self, args: &[OsString]) -> io::Error {
        use std::os::unix::process::CommandExt as _;
        #[expect(
            clippy::disallowed_methods,
            reason = "this module is the one place allowed to spawn (ADR 0010, ADR 0394)"
        )]
        std::process::Command::new(self.path()).args(args).exec()
    }

    /// Fails: only Unix has it.
    #[cfg(not(unix))]
    pub fn take_over(&self, _args: &[OsString]) -> io::Error {
        io::ErrorKind::Unsupported.into()
    }
}
