//! The `[sessions]` settings in force that a session's start reads (ADR 0121, ADR 0312): its
//! `claude`, whether it starts through a host, the steering hook, and the variables it takes;
//! and those each look applies to the sessions there are.
//!
//! Must not depend on: winit or the GPU; this only reads and carries out what a look applied.

impl super::Configuration {
    /// `[sessions] claude` in force: the executable a hosted session runs, by absolute path, if
    /// the file names one (ADR 0121).
    pub(in crate::app) fn session_claude(&self) -> Option<&std::path::Path> {
        self.in_force.sessions.claude.as_deref()
    }

    /// Whether a new native session of the person's runs on opencode, `[sessions] driver`
    /// (ADR 0341).
    pub(in crate::app) fn opencode_first(&self) -> bool {
        self.in_force.sessions.drivers.opencode_first
    }

    /// `[sessions] opencode` in force.
    pub(in crate::app) fn session_opencode(&self) -> Option<&std::path::Path> {
        self.in_force.sessions.drivers.opencode.as_deref()
    }

    /// Whether opencode's own permissions decide what its sessions ask, as oso's start had it.
    pub(in crate::app) fn opencode_own_permissions(&self) -> bool {
        self.launched.opencode_own
    }

    /// The drivers agents may start sessions on, `[sessions] agent_drivers`, as oso's start had it.
    pub(in crate::app) fn agent_drivers(&self) -> crate::config::AgentDrivers {
        self.launched.agent_drivers
    }

    /// What new orchestrators run on, `[spaces] orchestrator-driver`, as oso's start had it.
    pub(in crate::app) fn orchestrators(&self) -> crate::sessions::driver::Driver {
        self.launched.orchestrators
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

impl super::App {
    /// Applies the `[sessions]` settings in force that need no new session, on every look.
    pub(super) fn apply_sessions(&mut self) {
        // `[sessions.notify]` applies from the next change of a session's state.
        let sessions = &self.configuration.in_force.sessions;
        self.watch.set_toggles(sessions.notify);
        self.watch.ringer.set_rules(sessions.sound);
        self.watch.set_spinner(!sessions.no_spinner);
        self.watch.set_blink(!sessions.no_blink);
        // Wrapped again only when it changes, as on a resize (ADR 0327), and so laid out.
        self.editor.set_session_text_width(sessions.text_width());
        self.editor.set_session_text_centred(!sessions.text.left);
        // The composers name their send key (ADR 0305), which this changes (ADR 0340).
        if self.dispatcher.set_ret_sends(sessions.ret_sends) {
            self.forget_named_keys();
        }
    }
}
