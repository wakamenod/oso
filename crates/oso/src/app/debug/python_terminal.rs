//! A Python program under the debugger in a terminal of oso's (ADR 0371): the small file that debugpy's adapter starts in
//! place of a Python, and the terminal that it makes the program's.
//!
//! Must not depend on: the editor's state, or the messages an adapter sends.
//!
//! - **The adapter starts all of it itself, as without a terminal, and asks oso for nothing.** It is told a file of oso's to run its
//!   own launcher with. That file takes the terminal and then becomes the project's Python with the same words.
//! - The file is written anew for each start, below oso's own directory, where only the person can write. It is looked at
//!   again before the adapter starts, and goes once the program runs, and with the session.
//! - The file's two variables go to the adapter. The file takes them out, so the program does not get them.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use oso_core::buffer::BufferId;
use oso_dap::ask::Launch;

use super::place::{self, Place};
use crate::terminal::shell;

/// The file, and its name.
const TEXT: &str = include_str!("python_terminal/oso_in_terminal.sh");
const NAME: &str = "oso_in_terminal";
/// What it reads: the Python that it becomes, and the terminal's name.
const PYTHON: &str = "OSO_DEBUG_PYTHON";
const TERMINAL: &str = "OSO_DEBUG_TERMINAL";

/// Opens the terminal and hands it to the UI thread; gives its name. It is asked on the session's thread.
pub(super) type Opens = Box<dyn FnOnce() -> Result<PathBuf, String> + Send>;

/// The terminal that a Python program is to have.
pub(super) struct InTerminal {
    pub(super) buffer: BufferId,
    /// The start's number.
    pub(super) number: u64,
    pub(super) opens: Opens,
}

/// What a start gets so that its program has the terminal.
pub(super) struct Given {
    pub(super) launch: Launch,
    /// For the adapter.
    pub(super) set: [(&'static str, OsString); 2],
    /// Where the file is, which goes with the session.
    pub(super) place: Place,
    /// The file.
    pub(super) file: PathBuf,
}

impl InTerminal {
    /// Has the program of `launch`, which `python` runs, get the terminal. It writes the file below oso's directory `state`.
    ///
    /// # Errors
    ///
    /// Why it cannot, for a person. Nothing was started.
    pub(super) fn give(self, launch: Launch, python: &Path, state: &Path) -> Result<Given, String> {
        let place = Place::of_script(state, self.number);
        place::make(place.path())?;
        let file = place.path().join(NAME);
        written(&file).map_err(|error| format!("{} cannot be written: {error}", file.display()))?;
        let launch = (launch.in_terminal(&file))
            .map_err(|_| "The path of oso's own directory is not UTF-8".to_owned())?;
        let launch = (shell::set_without_shell().iter()).fold(launch, |launch, (name, value)| {
            launch.with_variable(name, &value.to_string_lossy())
        });
        let terminal = (self.opens)()?;
        let set = [(PYTHON, python.into()), (TERMINAL, terminal.into())];
        Ok(Given {
            launch,
            set,
            place,
            file,
        })
    }
}

/// Writes the file to `path`, where nothing may be yet, so that this user alone can change or start it.
fn written(path: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o700);
    let mut file = options.open(path)?;
    file.write_all(TEXT.as_bytes())
}

/// Whether `file` is as it was written.
///
/// # Errors
///
/// That it is not, for a person.
pub(super) fn unchanged(file: &Path) -> Result<(), String> {
    if crate::own_file::is_right(file, TEXT.as_bytes()).unwrap_or(false) {
        return Ok(());
    }
    Err(format!("{} was changed since oso wrote it", file.display()))
}

/// Removes `file`, which the adapter has started by now.
pub(super) fn read_by_now(file: &Path) {
    // What is left goes with the session.
    let _ = fs::remove_file(file);
}

#[cfg(all(test, unix))]
mod tests;
