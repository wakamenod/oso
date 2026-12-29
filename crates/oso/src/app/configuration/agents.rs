//! The settings that widen what agents may do, applied at oso's start only (ADR 0135, ADR
//! 0230, ADR 0293, ADR 0331): what a look's changes come to for them, and what is said of it.
//!
//! Must not depend on: winit or the GPU; this only carries out what a look found.

use super::super::App;
use crate::config::{Changes, Look};

impl App {
    /// `[browser] agent_read_sites` on this look, if the launch's or changed: what an agent's
    /// restart compares the file with, and in a build with the browser, what the person is
    /// asked about or what narrows what applies (ADR 0293). What to say.
    pub(super) fn apply_read_sites(
        &mut self,
        sites: Option<Vec<String>>,
        look: Look,
    ) -> Vec<String> {
        let Some(sites) = sites else {
            return Vec::new();
        };
        if look.launch {
            self.configuration.launched.read_sites.clone_from(&sites);
        }
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        return self.read_sites_configured(&sites, look.launch);
        #[cfg(not(all(feature = "browser", target_os = "macos", target_arch = "aarch64")))]
        Vec::new()
    }

    /// What agents may do without asking, applied at oso's start only, so that a session that
    /// writes the file gains nothing now (ADR 0135, ADR 0230, ADR 0331), and what an agent's
    /// restart compares the file with; and what to say of it, taken from `changes`.
    pub(super) fn apply_agents_launch(&mut self, changes: &mut Changes) -> Vec<String> {
        let channel_start = changes.start_channel;
        let (agent_starts, starts_later) =
            (changes.agent_starts, changes.agent_starts_later.take());
        let (agent_restarts, restarts_later) =
            (changes.agent_restarts, changes.agent_restarts_later.take());
        let (removals, removals_later) =
            (changes.agent_removals, changes.agent_removals_later.take());
        let (opencode_own, own_later) = (changes.opencode_own, changes.opencode_own_later.take());
        let (drivers, drivers_later) = (changes.agent_drivers, changes.agent_drivers_later.take());
        let (orchestrators, orchestrators_later) =
            (changes.orchestrators, changes.orchestrators_later.take());
        let name = self.configuration.name.clone();
        let mut said = Vec::new();
        if let Some(starts) = agent_starts {
            self.hosting.tools.agent_starts = starts;
            if starts.on {
                said.push(format!(
                    "Sessions started by agents start without asking, as {name} says \
                     (agent-starts-ask stops it)"
                ));
            }
        }
        said.extend(starts_later);
        if let Some(restarts) = agent_restarts {
            self.restart.agent.allowed = restarts;
            if restarts {
                said.push(format!(
                    "Agents' restarts of oso into a new build go without asking, as {name} says \
                     (agent-restarts-ask stops it)"
                ));
            }
        }
        said.extend(restarts_later);
        if removals == Some(true) {
            said.push(format!(
                "A space's orchestrator removes its space's worktrees not landed without asking, \
                 saving their uncommitted and untracked files as a patch first, as {name} says"
            ));
        }
        said.extend(removals_later);
        if opencode_own == Some(true) {
            said.push(format!(
                "opencode's own permissions decide what its sessions ask, as {name} says"
            ));
        }
        said.extend(own_later);
        said.extend(drivers_later);
        said.extend(orchestrators_later);
        if let Some(starts) = agent_starts {
            self.configuration.launched = crate::config::LaunchOnly {
                channel_start,
                starts,
                restarts: agent_restarts.unwrap_or(false),
                removes: removals.unwrap_or(false),
                opencode_own: opencode_own.unwrap_or(false),
                agent_drivers: drivers.unwrap_or_default(),
                orchestrators: orchestrators.unwrap_or_default(),
                read_sites: Vec::new(),
            };
        }
        said
    }
}
