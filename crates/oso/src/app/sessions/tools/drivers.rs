//! What a session an agent's tool starts runs on (ADR 0341, "The tools"): the rules of
//! `sessions::tools::drivers` with the agent's own driver and the person's list.
//!
//! Must not depend on: key presses or how a frame is drawn.

use super::Caller;
use crate::app::App;
use crate::channel::protocol::sessions::StartsAs;
use crate::config::AgentDrivers;
use crate::sessions::driver::Driver;
use crate::sessions::tools::drivers::{NOT_YET, driver_of, opencode_takes};

impl App {
    /// Puts the driver of `caller`'s start in `runs`: the one its call names, or else the caller's
    /// own, which is then named too unless it is Claude Code, so that the person is told of it.
    ///
    /// # Errors
    ///
    /// Why it does not start on that driver, for the agent.
    pub(super) fn settle_driver(&self, caller: &Caller, runs: &mut StartsAs) -> Result<(), String> {
        let own =
            (self.hosting.table().get(caller.key)).map_or(Driver::Claude, |session| session.driver);
        let listed = listed(self.configuration.agent_drivers());
        let driver = driver_of(runs.driver.and_then(Driver::named), own, listed)?;
        let said = runs.driver.is_some() || driver != Driver::Claude;
        runs.driver = said.then(|| driver.name());
        if driver == Driver::Opencode {
            opencode_takes(runs.model.as_deref(), runs.mode, std::env::consts::OS)?;
            return Err(NOT_YET.into());
        }
        Ok(())
    }
}

/// What the person lets agents use, `None` where they have no list.
fn listed(drivers: AgentDrivers) -> Option<&'static [Driver]> {
    let AgentDrivers::Listed { claude, opencode } = drivers else {
        return None;
    };
    Some(match (claude, opencode) {
        (true, true) => &[Driver::Claude, Driver::Opencode],
        (true, false) => &[Driver::Claude],
        (false, true) => &[Driver::Opencode],
        (false, false) => &[],
    })
}
