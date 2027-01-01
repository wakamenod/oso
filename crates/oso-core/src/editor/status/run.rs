//! The segment of the headers of a project's buffers that says how the run of its build or tests
//! does (ADR 0361).
//!
//! Must not depend on: the host's window, threads or I/O; it reads the state the host gave.

use std::fmt::Write as _;

use super::{GAP, Status};
use crate::editor::RunState;

/// What the headers say while a save runs the project's tests again, with the gap after it.
pub(super) const ON_SAVE: &str = "tests on save  ";

/// The whole minutes without output from which the headers say so: one that hangs looks like one that works.
const QUIET: u64 = 5;

/// `run 0:42`, `run 1:02:03`, `run 12:42, no output for 5 min`, `✗ 3 errors`, `✗ 2 failed` or, for a run that failed and named none, `✗ failed`,
/// and the gap after it into `status.run`, or nothing, and whether it failed.
pub(super) fn push_run(status: &mut Status, state: Option<RunState>) {
    let out = &mut status.run;
    out.clear();
    status.run_failed = matches!(
        state,
        Some(RunState::Failed { .. } | RunState::TestsFailed { .. })
    );
    // Writing to a string does not fail.
    let _ = match state {
        None => return,
        Some(RunState::Goes { seconds, quiet }) => {
            let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
            let said = match hours {
                0 => write!(out, "run {minutes}:{:02}", seconds % 60),
                _ => write!(out, "run {hours}:{minutes:02}:{:02}", seconds % 60),
            };
            match quiet {
                ..QUIET => said,
                _ => write!(out, ", no output for {quiet} min"),
            }
        }
        Some(RunState::Failed { errors: 0 }) => out.write_str("✗ failed"),
        Some(RunState::Failed { errors: 1 }) => out.write_str("✗ 1 error"),
        Some(RunState::TestsFailed { failed }) => write!(out, "✗ {failed} failed"),
        Some(RunState::Failed { errors }) => write!(out, "✗ {errors} errors"),
    };
    out.push_str(GAP);
}
