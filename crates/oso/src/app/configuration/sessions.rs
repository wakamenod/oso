//! The `[sessions]` settings in force that a session's start reads (ADR 0121, ADR 0312): its
//! `claude`, whether it starts through a host, the steering hook, and the variables it takes.
//!
//! Must not depend on: winit or the GPU; this only reads what a look applied.

impl super::Configuration {
    /// `[sessions] claude` in force: the executable a hosted session runs, by absolute path, if
    /// the file names one (ADR 0121).
    pub(in crate::app) fn session_claude(&self) -> Option<&std::path::Path> {
        self.in_force.sessions.claude.as_deref()
    }

    /// `[sessions] host` in force: whether a new native session starts through a host, true
    /// unless the file says `false` (ADR 0312, step 7b).
    pub(in crate::app) fn session_host(&self) -> bool {
        !self.in_force.sessions.no_host
    }

    /// `[sessions] steer_worktrees` in force: whether a session oso starts gets the hook that
    /// steers Claude away from its own worktree tools (ADR 0121, Q15).
    pub(in crate::app) fn steer_worktrees(&self) -> bool {
        self.in_force.sessions.steer_worktrees
    }

    /// `[sessions] env` in force: the variables a hosted session takes from oso's environment.
    pub(in crate::app) fn session_env(&self) -> &[String] {
        &self.in_force.sessions.env
    }
}
