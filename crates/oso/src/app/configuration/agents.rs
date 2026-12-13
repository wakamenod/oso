//! The settings that widen what agents may do, applied at oso's start only (ADR 0135, ADR
//! 0230, ADR 0293): what a look's changes come to for them, and what is said of it.
//!
//! Must not depend on: winit or the GPU; this only carries out what a look found.

use super::super::App;
use crate::config::Look;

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
    /// writes the file gains nothing now (ADR 0135, ADR 0230), and what an agent's restart
    /// compares the file with; and what to say of it.
    pub(super) fn apply_agents_launch(
        &mut self,
        channel_start: bool,
        (agent_starts, starts_later): (Option<crate::config::AgentStarts>, Option<String>),
        (agent_restarts, restarts_later): (Option<bool>, Option<String>),
    ) -> Vec<String> {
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
        if let Some(starts) = agent_starts {
            self.configuration.launched = crate::config::LaunchOnly {
                channel_start,
                starts,
                restarts: agent_restarts.unwrap_or(false),
                read_sites: Vec::new(),
            };
        }
        said
    }
}
