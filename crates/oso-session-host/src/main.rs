//! The executable of a native session's host (ADR 0312): all it does is
//! `oso_session_host::run`, which reads its start from descriptor 3, runs its one `claude`
//! and serves its stream until both end.
//!
//! Must not depend on: `oso` or any crate but oso-session-host.

fn main() -> std::process::ExitCode {
    oso_session_host::run()
}
