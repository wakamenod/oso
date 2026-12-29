//! A native session's host (ADR 0312): one process per `claude -p`, its parent, that keeps it
//! running and keeps its stream while no oso is attached; and the protocol oso speaks to it.
//!
//! Must not depend on: `oso` or any crate but oso-platform. The host never parses the stream,
//! writes a file, opens a network connection or starts a second process.
//!
//! - `attach`: oso's side of an attach: the hosts it finds, and the proof of one.
//! - `limits`: the bounds both ends check.
//! - `wire`: the frames oso and the host send each other, and their bytes.
//! - `log`: the stream log, in memory.
//! - `start`: the start oso sends, the host's socket, and `claude`'s spawn.
//! - `proof`: whether a peer may attach.
//! - `serve`: the host's life, its threads and the one that decides.

// oso attaches only on Unix, where hosts run.
#[cfg(unix)]
pub mod attach;
pub mod limits;
// Only the host keeps a log, and no host runs on Windows.
#[cfg(any(unix, test))]
mod log;
#[cfg(unix)]
mod proof;
#[cfg(unix)]
mod serve;
#[cfg(unix)]
mod start;
pub mod wire;

/// Runs the host: reads its start from descriptor 3, runs its `claude`, and serves its stream
/// until both end. What `main` returns: 0 once its owner acked `claude`'s end, or it ended
/// `claude` at `SIGTERM` or after the orphan timeout; 2 with no channel at descriptor 3, 3 with
/// no sandbox, 4 for a start that was not one, 5 for one that failed, 6 if `SIGTERM` could not
/// be taken, 7 for a start in versions this build does not share, 8 if it could not read its own
/// signature. oso reads 3, 5 and 8 to tell the person why a session has no host.
#[must_use]
pub fn run() -> std::process::ExitCode {
    #[cfg(unix)]
    return std::process::ExitCode::from(serve::run());
    #[cfg(not(unix))]
    return std::process::ExitCode::from(2);
}
