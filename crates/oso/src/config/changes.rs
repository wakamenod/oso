//! What a look at the configuration file comes to: when it came, and what of the settings
//! changed (ADR 0108, ADR 0110). `in_force` works it out, and the app only carries it out.
//!
//! Must not depend on: `app` or `dispatch`; applying a setting is the caller's.

use oso_core::editor::VisualAids;

use super::launch_only::AgentStarts;
use super::session_driver::AgentDrivers;
use crate::sessions::driver::Driver;

/// What a look's settings come to, against those in force before it.
#[derive(Debug, PartialEq, Eq)]
pub struct Changes {
    /// The visual aids' switches, if a setting of one changed.
    pub aids: Option<VisualAids>,
    /// Whether `RET` indents, if `[indent] electric` changed (ADR 0115).
    pub electric_indent: Option<bool>,
    /// Whether typed brackets and quotes go in pairs, if `[editing] auto-pair` changed (ADR
    /// 0218).
    pub electric_pair: Option<bool>,
    /// Whether a mode's indentation changed, for the buffers in it.
    pub mode_indents: bool,
    /// The theme to switch to, quietly, if the configured default changed.
    pub theme: Option<String>,
    /// Whether to start the agent channel.
    pub start_channel: bool,
    /// What to say of a change that applies only at the next start.
    pub later: Option<String>,
    /// Whether agents start sessions without asking, and how many, from the launch's look
    /// only (ADR 0135).
    pub agent_starts: Option<AgentStarts>,
    /// What to say of `[sessions] agents_start_without_asking`: not applied, or applying from
    /// the next start.
    pub agent_starts_later: Option<String>,
    /// Whether agents restart oso without asking, from the launch's look only (ADR 0230).
    pub agent_restarts: Option<bool>,
    /// What to say of `[sessions] agents_restart_without_asking`: not applied, or applying
    /// from the next start.
    pub agent_restarts_later: Option<String>,
    /// Whether a space's orchestrator removes its space's worktrees not landed without asking,
    /// from the launch's look only (ADR 0331).
    pub agent_removals: Option<bool>,
    /// What to say of `[sessions] orchestrators_remove_worktrees_without_asking`: not applied,
    /// or applying from the next start.
    pub agent_removals_later: Option<String>,
    /// Whether the person's own configuration of opencode decides what its sessions ask, from
    /// the launch's look only (ADR 0341).
    pub opencode_own: Option<bool>,
    /// What to say of `[sessions] opencode_permissions`: not applied, or applying from the next
    /// start.
    pub opencode_own_later: Option<String>,
    /// The drivers agents may start sessions on, from the launch's look only (ADR 0341).
    pub agent_drivers: Option<AgentDrivers>,
    /// What to say of `[sessions] agent_drivers`: not applied, or applying from the next start.
    pub agent_drivers_later: Option<String>,
    /// The driver new orchestrators run on, from the launch's look only (ADR 0341).
    pub orchestrators: Option<Driver>,
    /// What to say of `[spaces] orchestrator-driver`: not applied, or applying from the next start.
    pub orchestrators_later: Option<String>,
    /// Whether oso starts with spaces off, from the launch's look only (ADR 0194).
    pub spaces_off: bool,
    /// What to say of a changed `[spaces] enabled`, which applies from the next start.
    pub spaces_later: Option<String>,
    /// `[browser] agent_read_sites` as the file gives it now, on the launch's look, none from
    /// a file a group can change, or on a later one that changed it: the app applies the
    /// launch's once the person said `y`, and of a later one only what narrows it (ADR 0293).
    pub read_sites: Option<Vec<String>>,
    /// What to say of `[browser] agent_read_sites` at the launch: not applied.
    pub read_sites_refused: Option<String>,
}

/// When a look came.
#[derive(Debug, Clone, Copy, Default)]
pub struct Look {
    /// It is the launch's: the first, and no later one replaced it before it was taken.
    pub launch: bool,
    /// A dev restart's handoff set the theme and the aids before any look applied settings,
    /// so they win, and the file's become those in force without being applied (ADR 0108).
    pub handed_over: bool,
    /// Other users in a group can change the file, or the way to it: it does not start the
    /// agent channel, as they could otherwise open it at launch (ADR 0110), nor let agents
    /// start sessions without asking (ADR 0135).
    pub group_writes: bool,
}
