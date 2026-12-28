//! The segment of the selected window's header that says how a program under the debugger does (ADR 0371).
//!
//! Must not depend on: the host's window, threads or I/O; it reads the state the host gave.

use std::fmt::Write as _;

use super::cut::push_cut;
use super::{GAP, Status};
use crate::editor::debugging::Says;

/// The most cells a file's name takes.
const FILE_CELLS: usize = 32;

/// `debug: starting`, `debug 0:42`, `debug 1:02:03`, `stopped`, `stopped: total.rs:31`, or `debug: ending`, and
/// the gap after it into `status.debug`, or nothing, and whether the program stands.
pub(super) fn push_debugged(status: &mut Status, says: Option<Says<'_>>) {
    let out = &mut status.debug;
    out.clear();
    status.debug_stopped = matches!(says, Some(Says::StandsHere | Says::Stands(_)));
    // Writing to a string does not fail.
    match says {
        None => return,
        Some(Says::Starts) => out.push_str("debug: starting"),
        Some(Says::Ends) => out.push_str("debug: ending"),
        Some(Says::Runs(seconds)) => {
            let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
            let _ = match hours {
                0 => write!(out, "debug {minutes}:{:02}", seconds % 60),
                _ => write!(out, "debug {hours}:{minutes:02}:{:02}", seconds % 60),
            };
        }
        Some(Says::StandsHere | Says::Stands(None)) => out.push_str("stopped"),
        Some(Says::Stands(Some((path, row)))) => {
            out.push_str("stopped: ");
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            push_cut(out, &name, FILE_CELLS);
            let _ = write!(out, ":{}", row + 1);
        }
    }
    out.push_str(GAP);
}
