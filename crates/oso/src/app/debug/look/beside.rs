//! What a start has beside its adapter: a place made for it, what starts its program, and oso's file for Python's.
//!
//! Must not depend on: the editor's state.

use std::path::{Path, PathBuf};

use oso_dap::session::Starts;

use super::super::place::Place;
use super::{By, Start};

/// What a start has beside its adapter.
#[derive(Default)]
pub(super) struct Beside {
    /// What was made for it, which goes with the session.
    pub(super) place: Option<Place>,
    /// What starts the program in place of the adapter.
    pub(super) starts: Option<Starts>,
    /// oso's file in `place`, which goes once the program runs.
    pub(super) script: Option<PathBuf>,
}

/// What the start of `by` has beside it. A Python program, which `python` runs, gets its terminal by `start` here.
pub(super) fn beside(
    by: By,
    start: &mut Start,
    python: Option<PathBuf>,
    state: &Path,
) -> Result<Beside, String> {
    match by {
        By::Delve(place) => Ok(Beside {
            place: Some(place),
            ..Beside::default()
        }),
        By::Lldb { terminal, .. } => Ok(Beside {
            starts: terminal.map(|(_, starts)| starts),
            ..Beside::default()
        }),
        By::Debugpy(.., terminal) => {
            let Some((terminal, python)) = terminal.zip(python) else {
                return Ok(Beside::default());
            };
            let given = terminal.give(start.launch.clone(), &python, state)?;
            start.launch = given.launch;
            start.set.extend(given.set);
            Ok(Beside {
                place: Some(given.place),
                starts: None,
                script: Some(given.file),
            })
        }
    }
}
