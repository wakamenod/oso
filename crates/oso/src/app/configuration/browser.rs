//! `[browser]` as in force, for the browser's parts of the app (ADR 0206): read where each
//! applies, so that a change takes effect there.
//!
//! Must not depend on: the browser's state; this only reads the settings in force.

use super::Configuration;

impl Configuration {
    /// `[browser] update` in force: whether the CEF updater looks about once a day (ADR 0206).
    pub(in crate::app) fn browser_daily_check(&self) -> bool {
        self.in_force.browser_daily_check
    }

    /// `[browser] hidden_pages`: how many pages shown in no window stay open (ADR 0206, B2b).
    pub(in crate::app) fn hidden_pages(&self) -> usize {
        self.in_force.hidden_pages
    }

    /// `[browser] search`: the search engine's address, `%s` where the words go (ADR 0206, B4a).
    pub(in crate::app) fn browser_search(&self) -> &str {
        &self.in_force.browser_search
    }

    /// `[browser] calendar`: the address `browser-calendar` shows (ADR 0253).
    pub(in crate::app) fn browser_calendar(&self) -> &str {
        &self.in_force.browser_calendar
    }

    /// `[browser] brave_sites`: the hosts that open in Brave, not in oso (ADR 0206, B4f).
    pub(in crate::app) fn brave_sites(&self) -> &[String] {
        &self.in_force.brave_sites
    }

    /// `[browser] agent_sites`: the hosts an agent's pages may load (ADR 0206, B6a).
    pub(in crate::app) fn agent_sites(&self) -> &[String] {
        &self.in_force.agent_sites
    }

    /// `[browser] extensions`: the extensions to load from the browser's next start (ADR
    /// 0206, B5).
    pub(in crate::app) fn browser_extensions(&self) -> &[String] {
        &self.in_force.browser_extensions
    }

    /// `[browser] start`: whether CEF starts ahead of the first page (ADR 0206, "Starting
    /// ahead"); `None` leaves it to whether the browser was used lately.
    pub(in crate::app) fn browser_start(&self) -> Option<crate::config::BrowserStart> {
        self.in_force.browser_start
    }
}
